//! Todo lo que toca el disco: recorrer el origen, leer por bloques, escribir
//! la descarga parcial y moverla a su sitio al terminar.

use std::{
    collections::{BTreeSet, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use bytes::Bytes;

use crate::{
    paths,
    protocol::{Bitmap, ChunkHeader, FileEntry, Layout, MAX_FILES},
    store::write_atomic,
};

/// Dos descargas que acaban a la vez no pueden elegir el mismo nombre libre:
/// `rename` pisaría el archivo de la primera.
static COMMIT: Mutex<()> = Mutex::new(());

/// Margen libre que se exige además de lo que se va a escribir.
const SPACE_MARGIN: u64 = 64 * 1024 * 1024;

pub struct Source {
    pub files: Vec<FileEntry>,
    pub dirs: Vec<String>,
    /// Ruta real de cada entrada de `files`.
    pub real: Vec<PathBuf>,
}

fn mtime_of(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

/// Recorre lo que el usuario ha elegido. No sigue enlaces simbólicos.
pub fn scan(inputs: &[PathBuf]) -> Result<Source> {
    let mut out = Source { files: vec![], dirs: vec![], real: vec![] };
    let mut used: HashSet<String> = HashSet::new();
    for input in inputs {
        // El elegido a mano sí se resuelve: es una decisión explícita.
        let input = fs::canonicalize(input).with_context(|| format!("no encuentro {}", input.display()))?;
        let meta = fs::metadata(&input)?;
        let name = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("no puedo enviar una unidad entera; elige una carpeta o archivos"))?;
        let name = unique(name, meta.is_dir(), &mut used);
        walk(&input, name, &meta, &mut out)?;
    }
    if out.files.is_empty() && out.dirs.is_empty() {
        bail!("no hay nada que enviar");
    }
    paths::check_set(
        out.files.iter().map(|f| f.path.as_str()),
        out.dirs.iter().map(String::as_str),
    )?;
    Ok(out)
}

/// Dos `informe.pdf` de carpetas distintas no pueden llamarse igual al llegar.
fn unique(name: &str, is_dir: bool, used: &mut HashSet<String>) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut candidate = name.to_string();
    let mut n = 1;
    while !used.insert(candidate.to_lowercase()) {
        n += 1;
        candidate = format!("{stem} ({n}){ext}");
    }
    candidate
}

fn walk(real: &Path, rel: String, meta: &fs::Metadata, out: &mut Source) -> Result<()> {
    if out.files.len() + out.dirs.len() >= MAX_FILES {
        bail!("demasiados archivos (máximo {MAX_FILES}); comprime la carpeta antes");
    }
    if meta.is_file() {
        out.files.push(FileEntry { path: rel, size: meta.len(), mtime: mtime_of(meta) });
        out.real.push(real.to_path_buf());
    } else if meta.is_dir() {
        out.dirs.push(rel.clone());
        let mut children = fs::read_dir(real)
            .with_context(|| format!("no puedo abrir {}", real.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by_key(|e| e.file_name());
        for child in children {
            let kind = child.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            let name = child
                .file_name()
                .into_string()
                .map_err(|n| anyhow!("nombre ilegible: {}", n.to_string_lossy()))?;
            walk(&child.path(), format!("{rel}/{name}"), &child.metadata()?, out)?;
        }
    }
    Ok(())
}

/// Abre reintentando: en Windows el antivirus u otro programa puede tener el
/// archivo cogido un momento.
fn open_retry(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut opts, 0x0800_0000); // SEQUENTIAL_SCAN
    let mut wait = Duration::from_millis(100);
    let mut last = None;
    for _ in 0..5 {
        match opts.open(path) {
            Ok(f) => return Ok(f),
            Err(e) => last = Some(e),
        }
        thread::sleep(wait);
        wait *= 2;
    }
    Err(anyhow!(last.unwrap())).with_context(|| format!("no puedo leer {}", path.display()))
}

fn ensure_unchanged(file: &File, entry: &FileEntry) -> Result<()> {
    let meta = file.metadata()?;
    if meta.len() != entry.size || mtime_of(&meta) != entry.mtime {
        bail!("«{}» ha cambiado mientras se enviaba; vuelve a enviarlo", entry.path);
    }
    Ok(())
}

/// Hilo lector: va en orden (lo mejor para HDD y SSD) y se frena solo cuando
/// la cola hacia la red está llena.
pub fn read_chunks(
    source: &Source,
    layout: &Layout,
    have: &Bitmap,
    tx: flume::Sender<(ChunkHeader, Bytes)>,
) -> Result<()> {
    for (i, entry) in source.files.iter().enumerate() {
        let wanted: Vec<u32> = layout.chunks_of(i).filter(|&c| !have.get(c)).collect();
        if wanted.is_empty() {
            continue;
        }
        let mut file = open_retry(&source.real[i])?;
        ensure_unchanged(&file, entry)?;
        let mut pos = 0;
        for index in wanted {
            let (_, offset, len) = layout.locate(index).expect("bloque del propio reparto");
            if offset != pos {
                file.seek(SeekFrom::Start(offset))?;
            }
            let mut buf = vec![0; len as usize];
            file.read_exact(&mut buf)
                .with_context(|| format!("«{}» ha cambiado o no se puede leer", entry.path))?;
            pos = offset + u64::from(len);
            let header = ChunkHeader { index, len, hash: *blake3::hash(&buf).as_bytes() };
            if tx.send((header, Bytes::from(buf))).is_err() {
                return Ok(()); // la red se ha cortado; ya informará ella
            }
        }
        ensure_unchanged(&file, entry)?;
    }
    Ok(())
}

#[cfg(unix)]
fn write_at(file: &File, buf: &[u8], offset: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, buf, offset)
}

#[cfg(windows)]
fn write_at(file: &File, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_write(buf, offset)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

fn disk_error(e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::StorageFull {
        anyhow!("el disco se ha llenado")
    } else {
        anyhow!(e).context("error escribiendo en disco")
    }
}

/// Reparte `count` tareas de disco entre varios hilos.
fn in_parallel(count: usize, task: impl Fn(usize) -> Result<()> + Sync) -> Result<()> {
    let next = AtomicUsize::new(0);
    let threads = count.min(16);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        return Ok(());
                    }
                    task(i)?;
                })
            })
            .collect();
        workers.into_iter().try_for_each(|w| w.join().map_err(|_| anyhow!("fallo al guardar"))?)
    })
}

/// Descarga a medias: `<descargas>/.tirolina-parcial/<id>/{data/…, state}`
pub struct Partial {
    root: PathBuf,
    data: PathBuf,
    files: Vec<FileEntry>,
    dirs: Vec<String>,
    layout: Layout,
    pub have: Arc<Mutex<Bitmap>>,
}

impl Partial {
    pub fn location(download_dir: &Path, id: &str) -> PathBuf {
        download_dir.join(".tirolina-parcial").join(id)
    }

    pub fn open(root: PathBuf, files: Vec<FileEntry>, dirs: Vec<String>, layout: Layout) -> Result<Self> {
        let data = root.join("data");
        fs::create_dir_all(&data).with_context(|| format!("no puedo crear {}", data.display()))?;
        let mut have = Bitmap::new(layout.chunk_count());
        if let Ok(saved) = fs::read(root.join("state"))
            && saved.len() == have.0.len()
        {
            have = Bitmap(saved);
        }
        // Un bloque solo cuenta si su archivo sigue ahí.
        let mut clean = Bitmap::new(layout.chunk_count());
        for (i, entry) in files.iter().enumerate() {
            let intact = fs::metadata(paths::join(&data, &entry.path)).is_ok_and(|m| m.len() == entry.size);
            if intact {
                for c in layout.chunks_of(i) {
                    if have.get(c) {
                        clean.set(c);
                    }
                }
            }
        }
        Ok(Self { root, data, files, dirs, layout, have: Arc::new(Mutex::new(clean)) })
    }

    pub fn bytes_done(&self) -> u64 {
        let have = self.have.lock().unwrap();
        (0..self.layout.chunk_count())
            .filter(|&c| have.get(c))
            .map(|c| u64::from(self.layout.locate(c).unwrap().2))
            .sum()
    }

    /// Falla al principio, no al 95 %.
    pub fn check_space(&self) -> Result<()> {
        let needed: u64 = self
            .files
            .iter()
            .filter(|f| !fs::metadata(paths::join(&self.data, &f.path)).is_ok_and(|m| m.len() == f.size))
            .map(|f| f.size)
            .sum();
        let free = fs4::available_space(&self.data)?;
        if needed > 0 && free < needed.saturating_add(SPACE_MARGIN) {
            bail!(
                "no hay sitio en disco: hacen falta {:.1} GB y quedan {:.1} GB",
                needed as f64 / 1e9,
                free as f64 / 1e9
            );
        }
        Ok(())
    }

    fn create_parent(path: &Path) -> Result<()> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        Ok(())
    }

    fn open_for_write(&self, file: usize) -> Result<File> {
        let entry = &self.files[file];
        let path = paths::join(&self.data, &entry.path);
        Self::create_parent(&path)?;
        let f = OpenOptions::new().write(true).create(true).truncate(false).open(&path)?;
        if f.metadata()?.len() != entry.size {
            f.set_len(entry.size).map_err(disk_error)?;
        }
        Ok(f)
    }

    /// Hilo escritor. Recibe bloques ya verificados hasta que no falte ninguno.
    pub fn write_chunks(&self, rx: flume::Receiver<(ChunkHeader, Vec<u8>)>, on_written: impl Fn(u64)) -> Result<()> {
        let mut missing = {
            let have = self.have.lock().unwrap();
            (0..self.layout.chunk_count()).filter(|&c| !have.get(c)).count()
        };
        let saver = Saver::start(self.root.join("state"), self.have.clone());
        let mut open: Option<(usize, File)> = None;
        while missing > 0 {
            let Ok((header, body)) = rx.recv() else {
                return Err(anyhow!("conexión interrumpida"));
            };
            let (file, offset, len) = self
                .layout
                .locate(header.index)
                .ok_or_else(|| anyhow!("bloque fuera de rango"))?;
            if body.len() != len as usize {
                bail!("bloque con tamaño incorrecto");
            }
            if self.have.lock().unwrap().get(header.index) {
                continue;
            }
            if open.as_ref().is_none_or(|(i, _)| *i != file) {
                open = Some((file, self.open_for_write(file)?));
            }
            write_at(&open.as_ref().unwrap().1, &body, offset).map_err(disk_error)?;
            // El aviso va antes que la marca: el guardado depende de ese orden.
            saver.dirty(paths::join(&self.data, &self.files[file].path));
            self.have.lock().unwrap().set(header.index);
            missing -= 1;
            on_written(u64::from(len));
        }
        drop(saver);
        Ok(())
    }

    /// Todo está: fecha original, a disco y a su sitio definitivo.
    pub fn commit(&self, download_dir: &Path) -> Result<Vec<PathBuf>> {
        for d in &self.dirs {
            fs::create_dir_all(paths::join(&self.data, d))?;
        }
        // En paralelo: con miles de archivos pequeños, vaciarlos a disco de uno
        // en uno tarda más que la propia transferencia.
        in_parallel(self.files.len(), |i| {
            let entry = &self.files[i];
            let f = if entry.size == 0 {
                self.open_for_write(i)?
            } else {
                OpenOptions::new().write(true).open(paths::join(&self.data, &entry.path))?
            };
            if let Some(t) = SystemTime::UNIX_EPOCH.checked_add(Duration::from_nanos(entry.mtime)) {
                let _ = f.set_modified(t);
            }
            f.sync_all().map_err(disk_error)
        })?;
        let tops: BTreeSet<&str> = self
            .files
            .iter()
            .map(|f| f.path.as_str())
            .chain(self.dirs.iter().map(String::as_str))
            .map(|p| p.split('/').next().unwrap())
            .collect();
        let mut saved = vec![];
        let _one_at_a_time = COMMIT.lock().unwrap_or_else(|e| e.into_inner());
        for top in tops {
            let from = self.data.join(top);
            let is_dir = from.is_dir();
            let mut wait = Duration::from_millis(100);
            loop {
                let to = paths::free_name(download_dir, top, is_dir);
                match fs::rename(&from, &to) {
                    Ok(()) => {
                        saved.push(to);
                        break;
                    }
                    Err(_) if wait < Duration::from_secs(4) => {
                        thread::sleep(wait);
                        wait *= 2;
                    }
                    Err(e) => return Err(anyhow!(e).context(format!("no puedo guardar «{top}»"))),
                }
            }
        }
        discard(&self.root);
        Ok(saved)
    }
}

/// Borra una descarga a medias (y la carpeta contenedora si queda vacía).
pub fn discard(root: &Path) {
    // Cinturón de seguridad: solo se borra dentro de `.tirolina-parcial`.
    let Some(parent) = root.parent() else { return };
    if parent.file_name().is_some_and(|n| n == ".tirolina-parcial") {
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir(parent);
    }
}

/// Apunta el progreso cada segundo, siempre DESPUÉS de vaciar los datos a
/// disco: así el mapa nunca promete bloques que un corte de luz se lleve.
struct Saver {
    tx: mpsc::Sender<PathBuf>,
    handle: Option<thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

impl Saver {
    fn start(state: PathBuf, have: Arc<Mutex<Bitmap>>) -> Self {
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let handle = thread::spawn(move || {
            let mut dirty: HashSet<PathBuf> = HashSet::new();
            let mut saved = have.lock().unwrap().0.clone();
            loop {
                for _ in 0..10 {
                    if stopping.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::park_timeout(Duration::from_millis(150));
                }
                let last = stopping.load(Ordering::Relaxed);
                // Primero la foto del mapa y luego los archivos que la cubren.
                let snapshot = have.lock().unwrap().0.clone();
                dirty.extend(rx.try_iter());
                if snapshot != saved {
                    let list: Vec<&PathBuf> = dirty.iter().collect();
                    let synced = in_parallel(list.len(), |i| {
                        Ok(OpenOptions::new().write(true).open(list[i])?.sync_data()?)
                    })
                    .is_ok();
                    if synced && write_atomic(&state, &snapshot).is_ok() {
                        saved = snapshot;
                        dirty.clear();
                    }
                }
                if last {
                    return;
                }
            }
        });
        Self { tx, handle: Some(handle), stop }
    }

    fn dirty(&self, path: PathBuf) {
        let _ = self.tx.send(path);
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}
