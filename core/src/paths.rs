//! Validación de las rutas que llegan de fuera y nombres libres en destino.
//!
//! Regla de oro: nada de lo que manda el otro lado toca el disco sin pasar
//! antes por aquí.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};

const MAX_PATH_BYTES: usize = 1024;
const MAX_COMPONENT_BYTES: usize = 240;
const MAX_DEPTH: usize = 64;

/// Nombres que Windows trata como dispositivos, con o sin extensión.
fn is_reserved(stem: &str) -> bool {
    let s = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    if matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(3).collect();
    let tail: Vec<char> = chars.collect();
    (head == "COM" || head == "LPT")
        && tail.len() == 1
        && matches!(tail[0], '0'..='9' | '¹' | '²' | '³')
}

pub fn check_component(c: &str) -> Result<()> {
    if c.is_empty() || c == "." || c == ".." {
        bail!("componente de ruta no válido: {c:?}");
    }
    if c.len() > MAX_COMPONENT_BYTES {
        bail!("nombre demasiado largo");
    }
    if c.chars()
        .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        bail!("el nombre {c:?} tiene caracteres que Windows no admite");
    }
    if c.ends_with('.') || c.ends_with(' ') {
        bail!("el nombre {c:?} termina en punto o espacio");
    }
    if is_reserved(c.split('.').next().unwrap_or(c)) {
        bail!("{c:?} es un nombre reservado de Windows");
    }
    Ok(())
}

/// Comprueba una ruta relativa con separador `/`.
pub fn check_relative(path: &str) -> Result<()> {
    if path.is_empty() || path.len() > MAX_PATH_BYTES {
        bail!("ruta vacía o demasiado larga");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_DEPTH {
        bail!("demasiadas subcarpetas");
    }
    for part in parts {
        check_component(part)?;
    }
    Ok(())
}

/// Valida el conjunto entero: además de cada ruta, que no haya dos que en
/// Windows acaben siendo la misma, ni un archivo usado también como carpeta.
pub fn check_set<'a>(files: impl Iterator<Item = &'a str>, dirs: impl Iterator<Item = &'a str>) -> Result<()> {
    // clave en minúsculas -> (grafía original, es carpeta)
    let mut seen: HashMap<String, (String, bool)> = HashMap::new();
    let mut add = |path: &str, is_dir: bool| -> Result<()> {
        check_relative(path)?;
        let mut ends: Vec<usize> = path.match_indices('/').map(|(i, _)| i).collect();
        ends.push(path.len());
        for end in ends {
            let prefix = &path[..end];
            let prefix_is_dir = end < path.len() || is_dir;
            match seen.get(&prefix.to_lowercase()) {
                Some((orig, was_dir)) => {
                    if orig != prefix || *was_dir != prefix_is_dir || !prefix_is_dir {
                        bail!("dos elementos chocan en Windows: {orig:?} y {prefix:?}");
                    }
                }
                None => {
                    seen.insert(prefix.to_lowercase(), (prefix.to_string(), prefix_is_dir));
                }
            }
        }
        Ok(())
    };
    for d in dirs {
        // Una carpeta puede venir repetida como prefijo de sus archivos.
        add(d, true)?;
    }
    for f in files {
        add(f, false)?;
    }
    Ok(())
}

/// Convierte una ruta ya validada en una ruta real bajo `root`.
pub fn join(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

/// `foto.png` -> `foto (2).png` si ya existe.
pub fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let first = dir.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| p.symlink_metadata().is_err())
        .expect("siempre hay un número libre")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rechaza_rutas_peligrosas() {
        for bad in [
            "../x", "a/../b", "/etc/passwd", "C:/x", "a\\b", "a//b", "CON", "nul.txt", "a/COM1",
            "x.", "x ", "", "a/.", "lpt9.log", "a:stream", "a\u{0}b",
        ] {
            assert!(check_relative(bad).is_err(), "debería fallar: {bad:?}");
        }
        for ok in ["a.txt", "carpeta/sub/archivo (1).tar.gz", ".gitignore", "consola.log", "año/ñ.txt"] {
            assert!(check_relative(ok).is_ok(), "debería valer: {ok:?}");
        }
    }

    #[test]
    fn detecta_choques() {
        let none = std::iter::empty::<&str>;
        assert!(check_set(["A.txt", "a.TXT"].into_iter(), none()).is_err());
        assert!(check_set(["d/x", "D/y"].into_iter(), none()).is_err());
        assert!(check_set(["d", "d/y"].into_iter(), none()).is_err());
        assert!(check_set(["d/x", "d/x"].into_iter(), none()).is_err());
        assert!(check_set(["d/x", "d/y"].into_iter(), ["d", "d/vacia"].into_iter()).is_ok());
    }
}
