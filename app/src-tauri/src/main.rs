// En la versión final no se abre una consola detrás de la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod texts;
mod windows;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State, UserAttentionType, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;
use tirolina_core::{Contact, Direction, Engine, Event, Options, Settings, State as Transfer, TransferView};

/// Lo que ha llegado desde el clic derecho y aún no sabe para quién es.
#[derive(Default)]
struct Pending(Mutex<Vec<PathBuf>>);

fn queue_from_args(app: &AppHandle, args: impl IntoIterator<Item = String>) -> bool {
    let mut args = args.into_iter();
    if !args.any(|a| a == "--enviar") {
        return false;
    }
    let paths: Vec<PathBuf> = args.map(PathBuf::from).filter(|p| p.exists()).collect();
    app.state::<Pending>().0.lock().unwrap().extend(paths);
    // Con varios elementos marcados Windows abre una copia por cada uno: se juntan.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        show(&app);
        let _ = app.emit("pending", ());
    });
    true
}

#[tauri::command]
fn take_pending(pending: State<Pending>) -> Vec<PathBuf> {
    std::mem::take(&mut *pending.0.lock().unwrap())
}

fn integrate(settings: &Settings) {
    let label = texts::menu_label(&settings.language);
    if let Err(e) = windows::apply(settings.context_menu, label, settings.autostart) {
        tracing::warn!("no se ha podido tocar el registro: {e}");
    }
}

type Eng<'a> = State<'a, Arc<Engine>>;
type Answer<T = ()> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
struct Snapshot {
    id: String,
    settings: Settings,
    contacts: Vec<Contact>,
    transfers: Vec<TransferView>,
    presence: HashMap<String, bool>,
    version: &'static str,
}

#[tauri::command]
fn init(engine: Eng) -> Snapshot {
    Snapshot {
        id: engine.id(),
        settings: engine.settings(),
        contacts: engine.contacts(),
        transfers: engine.transfers(),
        presence: engine.presence(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command]
async fn send_paths(engine: Eng<'_>, peer: String, paths: Vec<PathBuf>) -> Answer<String> {
    engine.send(&peer, paths).await.map_err(text)
}

#[tauri::command]
async fn pick_and_send(app: AppHandle, engine: Eng<'_>, peer: String, folder: bool) -> Answer {
    let dialog = app.dialog().file();
    let picked = if folder { dialog.blocking_pick_folders() } else { dialog.blocking_pick_files() };
    let Some(picked) = picked else { return Ok(()) };
    let paths = picked.into_iter().filter_map(|p: FilePath| p.into_path().ok()).collect();
    engine.send(&peer, paths).await.map_err(text)?;
    Ok(())
}

/// Ctrl+V: envía lo que se haya copiado en el Explorador.
#[tauri::command]
async fn paste_and_send(engine: Eng<'_>, peer: String) -> Answer {
    let files = arboard::Clipboard::new()
        .and_then(|mut c| c.get().file_list())
        .unwrap_or_default();
    if files.is_empty() {
        return Err("No hay archivos copiados. Cópialos en el Explorador y vuelve a pulsar Ctrl+V.".into());
    }
    engine.send(&peer, files).await.map_err(text)?;
    Ok(())
}

#[tauri::command]
fn respond(engine: Eng, id: String, accept: bool) -> Answer {
    engine.respond(&id, accept).map_err(text)
}

#[tauri::command]
fn pause(engine: Eng, id: String) {
    engine.pause(&id);
}

#[tauri::command]
async fn resume(engine: Eng<'_>, id: String) -> Answer {
    engine.resume(&id).await.map_err(text)
}

#[tauri::command]
async fn cancel(engine: Eng<'_>, id: String) -> Answer {
    engine.cancel(&id);
    Ok(())
}

#[tauri::command]
async fn remove(engine: Eng<'_>, id: String) -> Answer {
    engine.remove(&id).map_err(text)
}

fn paths_of(engine: &Engine, id: &str) -> Answer<Vec<PathBuf>> {
    engine
        .transfers()
        .into_iter()
        .find(|t| t.id == id)
        .map(|t| t.paths)
        .filter(|p| !p.is_empty() && p.iter().all(|f| f.exists()))
        .ok_or_else(|| "Esos archivos ya no están donde se guardaron.".into())
}

#[tauri::command]
async fn reveal(engine: Eng<'_>, id: String) -> Answer {
    let paths = paths_of(&engine, &id)?;
    tauri_plugin_opener::reveal_item_in_dir(&paths[0]).map_err(text)
}

/// Deja lo recibido en el portapapeles para pegarlo donde se quiera.
#[tauri::command]
async fn copy_files(engine: Eng<'_>, id: String) -> Answer {
    let paths = paths_of(&engine, &id)?;
    arboard::Clipboard::new()
        .and_then(|mut c| c.set().file_list(&paths))
        .map_err(text)
}

#[tauri::command]
async fn copy_text(value: String) -> Answer {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(value))
        .map_err(text)
}

#[tauri::command]
async fn save_contact(engine: Eng<'_>, contact: Contact) -> Answer<Vec<Contact>> {
    engine.inner().save_contact(contact).map_err(text)?;
    Ok(engine.contacts())
}

#[tauri::command]
fn remove_contact(engine: Eng, id: String) -> Answer<Vec<Contact>> {
    engine.remove_contact(&id).map_err(text)?;
    Ok(engine.contacts())
}

#[tauri::command]
async fn save_settings(app: AppHandle, engine: Eng<'_>, settings: Settings) -> Answer {
    engine.set_settings(settings.clone()).map_err(text)?;
    integrate(&settings);
    // La bandeja cambia de idioma sin reiniciar.
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), tray_menu(&app, &settings.language)) {
        let _ = tray.set_menu(Some(menu));
    }
    Ok(())
}

#[tauri::command]
async fn pick_download_dir(app: AppHandle) -> Option<PathBuf> {
    app.dialog().file().blocking_pick_folder().and_then(|p| p.into_path().ok())
}

#[tauri::command]
async fn restart(app: AppHandle, engine: Eng<'_>) -> Answer {
    engine.shutdown().await;
    app.restart();
}

/// Versión nueva publicada en los releases de GitHub, si la hay.
#[tauri::command]
async fn update_check(app: AppHandle) -> Answer<Option<String>> {
    let found = app.updater().map_err(text)?.check().await.map_err(text)?;
    Ok(found.map(|u| u.version))
}

fn ensure_idle(engine: &Engine) -> Answer {
    if engine.transfers().iter().any(|t| t.state.is_live()) {
        return Err("Hay un envío en marcha. Actualiza cuando termine.".into());
    }
    Ok(())
}

/// Descarga (verificando la firma), instala y vuelve a abrir.
#[tauri::command]
async fn update_install(app: AppHandle, engine: Eng<'_>) -> Answer {
    ensure_idle(&engine)?;
    let Some(update) = app.updater().map_err(text)?.check().await.map_err(text)? else { return Ok(()) };
    let bytes = update.download(|_, _| {}, || {}).await.map_err(text)?;
    // Puede haber empezado algo mientras bajaba.
    ensure_idle(&engine)?;
    engine.shutdown().await;
    if let Err(e) = update.install(bytes) {
        tracing::error!("no se ha podido actualizar: {e}");
    }
    app.restart();
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(engine) = app.try_state::<Arc<Engine>>() {
            engine.shutdown().await;
        }
        app.exit(0);
    });
}

/// Con algo en marcha, que Windows no suspenda el PC a mitad de 200 GB.
fn keep_awake(app: &AppHandle, on: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const CONTINUOUS: u32 = 0x8000_0000;
        const SYSTEM_REQUIRED: u32 = 0x0000_0001;
        // El ajuste es por hilo: siempre desde el principal.
        let _ = app.run_on_main_thread(move || unsafe {
            SetThreadExecutionState(if on { CONTINUOUS | SYSTEM_REQUIRED } else { CONTINUOUS });
        });
    }
    #[cfg(not(windows))]
    let _ = (app, on);
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Avisa sin robar el foco: puede que estés en mitad de una partida.
fn announce(app: &AppHandle, event: &Event, told: &mut HashSet<(String, bool)>) {
    let Event::Transfer { transfer: t } = event else { return };
    let asking = t.state == Transfer::Asking;
    let arrived = t.state == Transfer::Done && t.direction == Direction::Receive;
    if !(asking || arrived) {
        return;
    }
    if !told.insert((t.id.clone(), asking)) {
        return;
    }
    let window = app.get_webview_window("main");
    let looking = window
        .as_ref()
        .is_some_and(|w| w.is_focused().unwrap_or(false) && w.is_visible().unwrap_or(false));
    if looking {
        return;
    }
    if let Some(w) = window {
        let _ = w.request_user_attention(Some(UserAttentionType::Informational));
    }
    let language = app.state::<Arc<Engine>>().settings().language;
    let [wants, arrived_title, from, ..] = texts::notices(&language);
    if asking {
        notify(app, &wants.replace("{}", &t.peer_name), &t.title);
    } else {
        notify(app, arrived_title, &format!("{} ({})", t.title, from.replace("{}", &t.peer_name)));
    }
}

fn start(app: &mut tauri::App) -> Result<(), String> {
    let env_dir = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let data_dir = match env_dir("TIROLINA_DATOS") {
        Some(d) => d,
        None => app.path().app_data_dir().map_err(text)?,
    };
    let download_dir = match env_dir("TIROLINA_DESCARGAS") {
        Some(d) => d,
        None => app.path().download_dir().map_err(text)?.join("Tirolina"),
    };
    std::fs::create_dir_all(&data_dir).map_err(text)?;
    // Registro para poder mirar qué ha pasado cuando algo falle.
    if let Ok(log) = std::fs::File::create(data_dir.join("tirolina.log")) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_env_filter("warn,tirolina=info,tirolina_core=info")
            .with_writer(std::sync::Mutex::new(log))
            .try_init();
    }
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Mi PC".into());

    let (engine, mut events) = tauri::async_runtime::block_on(Engine::start(Options {
        data_dir,
        download_dir,
        name,
        isolated: std::env::var_os("TIROLINA_AISLADO").is_some(),
    }))
    .map_err(text)?;
    tracing::info!("escuchando en {:?}", engine.local_addrs());
    integrate(&engine.settings());
    app.manage(engine);

    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let mut told = HashSet::new();
        let mut busy = HashSet::new();
        while let Some(event) = events.recv().await {
            announce(&handle, &event, &mut told);
            if let Event::Transfer { transfer: t } = &event {
                let moving = matches!(t.state, Transfer::Active | Transfer::Finishing | Transfer::Reconnecting);
                let changed = if moving { busy.insert(t.id.clone()) } else { busy.remove(&t.id) };
                if changed {
                    keep_awake(&handle, !busy.is_empty());
                }
            }
            let _ = handle.emit("engine", &event);
        }
    });
    Ok(())
}

fn tray_menu(app: &AppHandle, language: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let [.., open, exit] = texts::notices(language);
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", exit, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &exit])
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let language = app.state::<Arc<Engine>>().settings().language;
    let menu = tray_menu(app.handle(), &language)?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Tirolina")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "exit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn main() {
    let has_tray = Arc::new(AtomicBool::new(false));
    let tray_ready = has_tray.clone();
    let hint_shown = AtomicBool::new(false);
    tauri::Builder::default()
        // Dos copias a la vez se pelearían por la misma identidad.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !queue_from_args(app, args.clone()) && !args.iter().any(|a| a == "--oculto") {
                show(app);
            }
        }))
        .manage(Pending::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            if let Err(e) = start(app) {
                app.dialog()
                    .message(format!("Tirolina no ha podido arrancar:\n\n{e}"))
                    .blocking_show();
                std::process::exit(1);
            }
            match tray(app) {
                Ok(()) => tray_ready.store(true, Ordering::Relaxed),
                Err(e) => tracing::warn!("sin icono en la bandeja: {e}"),
            }
            // La ventana nace oculta: al arrancar con Windows se queda en la bandeja.
            let hidden = std::env::args().any(|a| a == "--oculto") && tray_ready.load(Ordering::Relaxed);
            if !queue_from_args(app.handle(), std::env::args_os().map(|a| a.to_string_lossy().into_owned())) && !hidden {
                show(app.handle());
            }
            Ok(())
        })
        .on_window_event(move |window, event| {
            // Cerrar la ventana no corta las transferencias: se queda en la bandeja.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if has_tray.load(Ordering::Relaxed) {
                    let _ = window.hide();
                    if !hint_shown.swap(true, Ordering::Relaxed) {
                        let language = window.state::<Arc<Engine>>().settings().language;
                        let [_, _, _, open_title, open_body, ..] = texts::notices(&language);
                        notify(window.app_handle(), open_title, open_body);
                    }
                } else {
                    quit(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            init,
            take_pending,
            send_paths,
            pick_and_send,
            paste_and_send,
            respond,
            pause,
            resume,
            cancel,
            remove,
            reveal,
            copy_files,
            copy_text,
            save_contact,
            remove_contact,
            save_settings,
            pick_download_dir,
            restart,
            update_check,
            update_install,
        ])
        .run(tauri::generate_context!())
        .expect("no se ha podido abrir la ventana");
}
