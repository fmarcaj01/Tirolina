//! Lo que se guarda entre arranques: identidad, ajustes, contactos e historial.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use iroh::SecretKey;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub name: String,
    pub download_dir: PathBuf,
    /// Sin servidores de internet: solo equipos de la misma red.
    #[serde(default)]
    pub lan_only: bool,
    /// Ignorar a quien no esté en contactos.
    #[serde(default)]
    pub contacts_only: bool,
    /// Idioma de la interfaz; vacío hasta que la app detecta el del sistema.
    #[serde(default)]
    pub language: String,
    /// «Enviar con Tirolina» en el clic derecho del Explorador.
    #[serde(default = "yes")]
    pub context_menu: bool,
    /// Arrancar con Windows, sin abrir la ventana.
    #[serde(default)]
    pub autostart: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// Recibir sin preguntar.
    #[serde(default)]
    pub auto_accept: bool,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("no puedo crear {}", dir.display()))?;
        Ok(Self { dir: dir.to_path_buf() })
    }

    /// La clave privada ES la identidad: se crea una vez y no sale del equipo.
    pub fn secret_key(&self) -> Result<SecretKey> {
        let path = self.dir.join("identity.key");
        match fs::read(&path) {
            Ok(bytes) => {
                let bytes: [u8; 32] = bytes
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("identity.key está dañado: {}", path.display()))?;
                Ok(SecretKey::from(bytes))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let bytes: [u8; 32] = rand::random();
                let mut opts = fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
                let mut file = opts.open(&path)?;
                file.write_all(&bytes)?;
                file.sync_all()?;
                Ok(SecretKey::from(bytes))
            }
            Err(e) => Err(e).context("no puedo leer la identidad"),
        }
    }

    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let path = self.dir.join(name);
        let data = fs::read(&path).ok()?;
        match serde_json::from_slice(&data) {
            Ok(v) => Some(v),
            Err(e) => {
                // No machacar un archivo dañado: se aparta para poder rescatarlo.
                tracing::warn!("{name} ilegible: {e}");
                let _ = fs::rename(&path, path.with_extension("json.roto"));
                None
            }
        }
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        write_atomic(&self.dir.join(name), &serde_json::to_vec_pretty(value)?)
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}
