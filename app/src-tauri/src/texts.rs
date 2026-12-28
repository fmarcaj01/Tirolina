//! Textos que salen fuera de la ventana: avisos, bandeja y Explorador.

/// [quiere enviarte, ha llegado, de, sigue abierta, explicación, abrir, salir]
pub fn notices(language: &str) -> [&'static str; 7] {
    match language {
        "en" => ["{} wants to send you something", "It has arrived", "from {}", "Tirolina is still running", "It stays in the tray so it can receive. Right-click › Quit to close it.", "Open Tirolina", "Quit"],
        "fr" => ["{} veut vous envoyer quelque chose", "C’est arrivé", "de {}", "Tirolina est toujours ouverte", "Elle reste dans la zone de notification pour recevoir. Clic droit › Quitter pour la fermer.", "Ouvrir Tirolina", "Quitter"],
        "de" => ["{} möchte dir etwas senden", "Angekommen", "von {}", "Tirolina läuft noch", "Sie bleibt im Infobereich, um empfangen zu können. Rechtsklick › Beenden zum Schließen.", "Tirolina öffnen", "Beenden"],
        "zh" => ["{} 想给你发送文件", "文件已送达", "来自 {}", "Tirolina 仍在运行", "它会留在托盘中以便接收。右键 › 退出即可关闭。", "打开 Tirolina", "退出"],
        "ru" => ["{} хочет отправить вам файл", "Файл получен", "от {}", "Tirolina всё ещё работает", "Она остаётся в трее, чтобы принимать файлы. Правый клик › Выход, чтобы закрыть.", "Открыть Tirolina", "Выход"],
        _ => ["{} quiere enviarte algo", "Ya ha llegado", "de {}", "Tirolina sigue abierta", "Está en la bandeja para poder recibir. Clic derecho › Salir para cerrarla.", "Abrir Tirolina", "Salir"],
    }
}

pub fn menu_label(language: &str) -> &'static str {
    match language {
        "en" => "Send with Tirolina",
        "fr" => "Envoyer avec Tirolina",
        "de" => "Mit Tirolina senden",
        "zh" => "用 Tirolina 发送",
        "ru" => "Отправить через Tirolina",
        _ => "Enviar con Tirolina",
    }
}
