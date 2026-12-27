//! Protocolo de red.
//!
//! Una conexión QUIC por envío:
//! * un stream bidireccional de control (oferta, respuesta, final);
//! * varios streams unidireccionales con los bloques, cada uno precedido de su
//!   índice, longitud y hash BLAKE3.
//!
//! No se calcula ningún hash antes de empezar: cada bloque se firma según se
//! lee, así un archivo de 240 GB empieza a salir al instante.

use anyhow::{Result, bail};
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const ALPN_TRANSFER: &[u8] = b"tirolina/transfer/1";
pub const ALPN_PING: &[u8] = b"tirolina/ping/1";

pub const CHUNK_SIZE: u64 = 4 * 1024 * 1024;
pub const MAX_FILES: usize = 200_000;
const MAX_FRAME: usize = 24 * 1024 * 1024;

/// Códigos al cerrar la conexión.
pub const CLOSE_DONE: u32 = 0;
pub const CLOSE_PAUSED: u32 = 1;
pub const CLOSE_CANCELLED: u32 = 2;
pub const CLOSE_ERROR: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    /// Ruta relativa con `/`.
    pub path: String,
    pub size: u64,
    /// Nanosegundos desde 1970.
    pub mtime: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub sender_name: String,
    pub files: Vec<FileEntry>,
    /// Carpetas (para no perder las vacías).
    pub dirs: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    /// Adelante. `have` es un mapa de bits de los bloques que ya tengo.
    Accept { have: Vec<u8> },
    Reject { reason: String },
    /// Todo recibido, verificado y en su sitio.
    Done,
    Error { message: String },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
pub struct ChunkHeader {
    pub index: u32,
    pub len: u32,
    pub hash: [u8; 32],
}

impl ChunkHeader {
    pub const SIZE: usize = 40;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut out = [0; Self::SIZE];
        out[0..4].copy_from_slice(&self.index.to_le_bytes());
        out[4..8].copy_from_slice(&self.len.to_le_bytes());
        out[8..].copy_from_slice(&self.hash);
        out
    }

    pub fn decode(b: &[u8; Self::SIZE]) -> Self {
        Self {
            index: u32::from_le_bytes(b[0..4].try_into().unwrap()),
            len: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            hash: b[8..].try_into().unwrap(),
        }
    }
}

/// Reparto de los archivos en bloques numerados de forma global.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Primer bloque de cada archivo, más el total al final.
    first: Vec<u32>,
    sizes: Vec<u64>,
    pub total_bytes: u64,
}

impl Layout {
    pub fn new(files: &[FileEntry]) -> Result<Self> {
        if files.len() > MAX_FILES {
            bail!("demasiados archivos (máximo {MAX_FILES}); comprime la carpeta antes");
        }
        let mut first = Vec::with_capacity(files.len() + 1);
        let mut next: u64 = 0;
        let mut total: u64 = 0;
        for f in files {
            first.push(next as u32);
            next += f.size.div_ceil(CHUNK_SIZE);
            total = total
                .checked_add(f.size)
                .filter(|t| *t <= (1 << 50))
                .ok_or_else(|| anyhow::anyhow!("tamaño total imposible"))?;
            if next > 64_000_000 {
                bail!("transferencia demasiado grande");
            }
        }
        first.push(next as u32);
        Ok(Self {
            first,
            sizes: files.iter().map(|f| f.size).collect(),
            total_bytes: total,
        })
    }

    pub fn chunk_count(&self) -> u32 {
        *self.first.last().unwrap()
    }

    /// (archivo, posición dentro del archivo, longitud)
    pub fn locate(&self, chunk: u32) -> Option<(usize, u64, u32)> {
        if chunk >= self.chunk_count() {
            return None;
        }
        // Último archivo cuyo primer bloque es <= chunk (salta los vacíos).
        let file = self.first.partition_point(|&f| f <= chunk) - 1;
        let offset = u64::from(chunk - self.first[file]) * CHUNK_SIZE;
        let len = (self.sizes[file] - offset).min(CHUNK_SIZE) as u32;
        Some((file, offset, len))
    }

    pub fn chunks_of(&self, file: usize) -> std::ops::Range<u32> {
        self.first[file]..self.first[file + 1]
    }
}

#[derive(Debug, Clone)]
pub struct Bitmap(pub Vec<u8>);

impl Bitmap {
    pub fn new(bits: u32) -> Self {
        Self(vec![0; bits.div_ceil(8) as usize])
    }
    pub fn get(&self, i: u32) -> bool {
        self.0
            .get((i / 8) as usize)
            .is_some_and(|b| b & (1 << (i % 8)) != 0)
    }
    pub fn set(&mut self, i: u32) {
        self.0[(i / 8) as usize] |= 1 << (i % 8);
    }
}

/// Identifica un envío por su contenido, para que volver a mandar lo mismo
/// reanude en lugar de empezar de cero.
pub fn transfer_key(sender: &[u8; 32], files: &[FileEntry], dirs: &[String]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(sender);
    for f in files {
        h.update(&(f.path.len() as u64).to_le_bytes());
        h.update(f.path.as_bytes());
        h.update(&f.size.to_le_bytes());
        h.update(&f.mtime.to_le_bytes());
    }
    h.update(b"dirs");
    for d in dirs {
        h.update(&(d.len() as u64).to_le_bytes());
        h.update(d.as_bytes());
    }
    h.finalize().to_hex()[..24].to_string()
}

pub async fn write_frame<T: Serialize>(s: &mut SendStream, msg: &T) -> Result<()> {
    let body = postcard::to_stdvec(msg)?;
    if body.len() > MAX_FRAME {
        bail!("lista de archivos demasiado grande");
    }
    s.write_all(&(body.len() as u32).to_le_bytes()).await?;
    s.write_all(&body).await?;
    Ok(())
}

pub async fn read_frame<T: DeserializeOwned>(r: &mut RecvStream) -> Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        bail!("mensaje demasiado grande");
    }
    // Se crece según llega: no reservamos 24 MB solo porque alguien lo diga.
    let mut body = Vec::new();
    while body.len() < len {
        let start = body.len();
        body.resize(start + (len - start).min(64 * 1024), 0);
        r.read_exact(&mut body[start..]).await?;
    }
    Ok(postcard::from_bytes(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(size: u64) -> FileEntry {
        FileEntry { path: "x".into(), size, mtime: 0 }
    }

    #[test]
    fn reparto_de_bloques() {
        let l = Layout::new(&[f(0), f(CHUNK_SIZE + 1), f(0), f(10)]).unwrap();
        assert_eq!(l.chunk_count(), 3);
        assert_eq!(l.locate(0), Some((1, 0, CHUNK_SIZE as u32)));
        assert_eq!(l.locate(1), Some((1, CHUNK_SIZE, 1)));
        assert_eq!(l.locate(2), Some((3, 0, 10)));
        assert_eq!(l.locate(3), None);
    }
}
