//! Clic derecho del Explorador y arranque con Windows. Todo en HKCU: no pide permisos.

#[cfg(windows)]
pub fn apply(context_menu: bool, label: &str, autostart: bool) -> std::io::Result<()> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    let exe = std::env::current_exe()?.display().to_string();
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for class in ["*", "Directory"] {
        let path = format!(r"Software\Classes\{class}\shell\Tirolina");
        if context_menu {
            let (key, _) = user.create_subkey(&path)?;
            key.set_value("", &label)?;
            key.set_value("Icon", &exe)?;
            // Sin esto Windows oculta la opción al marcar más de 15 elementos.
            key.set_value("MultiSelectModel", &"Player")?;
            key.create_subkey("command")?.0.set_value("", &format!("\"{exe}\" --enviar \"%1\""))?;
        } else {
            let _ = user.delete_subkey_all(&path);
        }
    }
    let (run, _) = user.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if autostart {
        run.set_value("Tirolina", &format!("\"{exe}\" --oculto"))?;
    } else {
        let _ = run.delete_value("Tirolina");
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply(_context_menu: bool, _label: &str, _autostart: bool) -> std::io::Result<()> {
    Ok(())
}
