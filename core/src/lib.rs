//! Motor de Tirolina: envío directo de archivos entre dos equipos.
//!
//! No sabe nada de ventanas: la interfaz llama a los métodos de [`Engine`] y
//! escucha los [`Event`] que salen por su canal.

mod disk;
mod model;
mod net;
pub mod paths;
pub mod protocol;
mod store;

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, ConnectionError, QuicTransportConfig, VarInt, presets},
};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Semaphore, mpsc, oneshot},
    time::timeout,
};

pub use model::{Direction, Event, State, TransferView};
pub use store::{Contact, Settings};

use disk::{Partial, Source};
use net::{DiskError, Meter, SourceError, Speed, Stop};
use protocol::*;

/// Envíos pendientes de aprobar que se toleran (en total y por equipo).
const MAX_ASKING: usize = 8;
const MAX_ASKING_PER_PEER: usize = 3;
/// Reintentos seguidos sin avanzar antes de rendirse (unos 6 minutos).
const MAX_RETRIES: u32 = 30;
/// Envíos terminados que se recuerdan.
const MAX_HISTORY: usize = 200;

pub struct Options {
    pub data_dir: PathBuf,
    pub download_dir: PathBuf,
    pub name: String,
    /// Sin descubrimiento ni internet; solo direcciones dadas a mano (pruebas).
    pub isolated: bool,
}

struct Slot {
    view: TransferView,
    /// Lo que se eligió para enviar.
    sources: Vec<PathBuf>,
    /// Descarga a medias.
    partial: Option<PathBuf>,
    stop: Option<Arc<Stop>>,
    decision: Option<oneshot::Sender<bool>>,
    /// Desde cuándo corre el cronómetro.
    since: Option<Instant>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    view: TransferView,
    sources: Vec<PathBuf>,
    partial: Option<PathBuf>,
}

/// Cómo ha acabado un intento.
enum Outcome {
    Done,
    Rejected(String),
    Paused(Option<String>),
    Cancelled(Option<String>),
    Failed(String),
    /// Se ha caído la red: se puede reintentar.
    Lost(String),
}

pub struct Engine {
    endpoint: Endpoint,
    store: store::Store,
    settings: Mutex<Settings>,
    contacts: Mutex<Vec<Contact>>,
    slots: Mutex<HashMap<String, Slot>>,
    /// Un solo intento a la vez por envío.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    presence: Mutex<HashMap<String, bool>>,
    /// Un solo guardado del historial a la vez.
    saving: Mutex<()>,
    hints: Mutex<HashMap<String, Vec<SocketAddr>>>,
    events: mpsc::UnboundedSender<Event>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn parse_id(id: &str) -> Result<EndpointId> {
    id.trim()
        .parse()
        .map_err(|_| anyhow!("ese ID no es válido: comprueba que lo has copiado entero"))
}

fn transport() -> QuicTransportConfig {
    // Ventanas grandes para llenar enlaces rápidos con latencia, y BBR3 porque
    // con Cubic (el de fábrica) un 0,1 % de pérdidas (normal por Wi-Fi o por
    // internet) deja la velocidad en unos pocos MB/s.
    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(32 << 20))
        .receive_window(VarInt::from_u32(96 << 20))
        .send_window(96 << 20)
        .congestion_controller_factory(Arc::new(noq_proto::congestion::Bbr3Config::default()))
        .build()
}

fn title_of(files: &[FileEntry], dirs: &[String]) -> String {
    let mut tops: Vec<&str> = dirs
        .iter()
        .map(String::as_str)
        .chain(files.iter().map(|f| f.path.as_str()))
        .map(|p| p.split('/').next().unwrap_or(p))
        .collect();
    tops.sort_unstable();
    tops.dedup();
    match tops.as_slice() {
        [] => "(vacío)".into(),
        [one] => one.to_string(),
        [first, rest @ ..] => format!("{first} y {} más", rest.len()),
    }
}

fn new_view(id: &str, direction: Direction, peer: &str, name: String) -> TransferView {
    TransferView {
        id: id.into(),
        direction,
        peer_id: peer.into(),
        peer_name: name,
        title: String::new(),
        file_count: 0,
        total: 0,
        done: 0,
        speed: 0,
        average: 0,
        eta_secs: None,
        state: State::Connecting,
        message: None,
        route: None,
        rtt_ms: None,
        limit: None,
        paths: vec![],
        created: now(),
        elapsed_ms: 0,
    }
}

/// Qué significa un error a la vista de quién ha cerrado y por qué.
fn classify(conn: &Connection, stop: &Stop, error: anyhow::Error) -> Outcome {
    if stop.token.is_cancelled() {
        return stopped(stop);
    }
    if let Some(e) = error.downcast_ref::<SourceError>() {
        return Outcome::Failed(e.0.clone());
    }
    if let Some(e) = error.downcast_ref::<DiskError>() {
        return Outcome::Failed(e.0.clone());
    }
    if let Some(ConnectionError::ApplicationClosed(close)) = conn.close_reason() {
        let reason = String::from_utf8_lossy(&close.reason).into_owned();
        match u64::from(close.error_code) as u32 {
            CLOSE_PAUSED => return Outcome::Paused(Some("En pausa desde el otro equipo".into())),
            CLOSE_CANCELLED => return Outcome::Cancelled(Some("Cancelado en el otro equipo".into())),
            CLOSE_ERROR => return Outcome::Failed(format!("En el otro equipo: {reason}")),
            _ => {}
        }
    }
    Outcome::Lost(format!("{error:#}"))
}

fn stopped(stop: &Stop) -> Outcome {
    match stop.code() {
        CLOSE_CANCELLED => Outcome::Cancelled(None),
        _ => Outcome::Paused(None),
    }
}

impl Engine {
    pub async fn start(opts: Options) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Event>)> {
        let store = store::Store::open(&opts.data_dir)?;
        let key = store.secret_key()?;
        let settings: Settings = store.load("settings.json").unwrap_or(Settings {
            name: opts.name,
            download_dir: opts.download_dir,
            lan_only: false,
            contacts_only: false,
            language: String::new(),
            context_menu: true,
            autostart: false,
        });
        store.save("settings.json", &settings)?;
        let contacts: Vec<Contact> = store.load("contacts.json").unwrap_or_default();

        let builder = if opts.isolated || settings.lan_only {
            Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
        } else {
            // DNS y relés públicos de n0: sirven para encontrarse fuera de casa.
            Endpoint::builder(presets::N0)
        };
        let endpoint = builder
            .secret_key(key)
            .alpns(vec![ALPN_TRANSFER.to_vec(), ALPN_PING.to_vec()])
            .transport_config(transport())
            .bind()
            .await
            .context("no se ha podido abrir la red")?;
        if !opts.isolated {
            match MdnsAddressLookup::builder().build(endpoint.id()) {
                Ok(mdns) => endpoint.address_lookup()?.add(mdns),
                Err(e) => tracing::warn!("sin descubrimiento en red local: {e}"),
            }
        }

        let (events, events_rx) = mpsc::unbounded_channel();
        let mut slots = HashMap::new();
        for mut r in store.load::<Vec<Record>>("history.json").unwrap_or_default() {
            if r.view.state.is_live() {
                r.view.state = State::Paused;
                r.view.message = Some("Se cerró la app a mitad".into());
                r.view.speed = 0;
                r.view.eta_secs = None;
            }
            slots.insert(
                r.view.id.clone(),
                Slot { view: r.view, sources: r.sources, partial: r.partial, stop: None, decision: None, since: None },
            );
        }
        let engine = Arc::new(Self {
            endpoint,
            store,
            settings: Mutex::new(settings),
            contacts: Mutex::new(contacts),
            slots: Mutex::new(slots),
            locks: Mutex::default(),
            presence: Mutex::default(),
            saving: Mutex::default(),
            hints: Mutex::default(),
            events,
        });
        tokio::spawn(engine.clone().accept_loop());
        tokio::spawn(engine.clone().presence_loop());
        Ok((engine, events_rx))
    }

    // ---- consultas y ajustes ----

    pub fn id(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn set_settings(&self, new: Settings) -> Result<()> {
        if new.name.trim().is_empty() || new.name.len() > 60 {
            bail!("pon un nombre de entre 1 y 60 caracteres");
        }
        if !new.download_dir.is_absolute() {
            bail!("elige una carpeta de descargas");
        }
        std::fs::create_dir_all(&new.download_dir).context("no puedo usar esa carpeta")?;
        self.store.save("settings.json", &new)?;
        *self.settings.lock().unwrap() = new;
        Ok(())
    }

    pub fn contacts(&self) -> Vec<Contact> {
        self.contacts.lock().unwrap().clone()
    }

    fn contact(&self, id: &str) -> Option<Contact> {
        self.contacts.lock().unwrap().iter().find(|c| c.id == id).cloned()
    }

    pub fn save_contact(self: &Arc<Self>, mut contact: Contact) -> Result<()> {
        let id = parse_id(&contact.id)?;
        if id == self.endpoint.id() {
            bail!("ese es tu propio ID");
        }
        contact.id = id.to_string();
        contact.name = contact.name.trim().chars().take(60).collect();
        if contact.name.is_empty() {
            bail!("ponle un nombre al contacto");
        }
        {
            let mut list = self.contacts.lock().unwrap();
            match list.iter_mut().find(|c| c.id == contact.id) {
                Some(old) => *old = contact.clone(),
                None => list.push(contact.clone()),
            }
            list.sort_by_key(|c| c.name.to_lowercase());
            self.store.save("contacts.json", &*list)?;
        }
        tokio::spawn(self.clone().ping(contact.id));
        Ok(())
    }

    pub fn remove_contact(&self, id: &str) -> Result<()> {
        let mut list = self.contacts.lock().unwrap();
        list.retain(|c| c.id != id);
        self.store.save("contacts.json", &*list)
    }

    pub fn transfers(&self) -> Vec<TransferView> {
        let mut all: Vec<_> = self.slots.lock().unwrap().values().map(|s| s.view.clone()).collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.created));
        all
    }

    pub fn presence(&self) -> HashMap<String, bool> {
        self.presence.lock().unwrap().clone()
    }

    /// Dirección fija para un equipo, además de lo que se descubra solo.
    pub fn add_address_hint(&self, peer: &str, addr: SocketAddr) {
        self.hints.lock().unwrap().entry(peer.into()).or_default().push(addr);
    }

    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.endpoint.bound_sockets()
    }

    fn address_of(&self, peer: &str) -> Result<EndpointAddr> {
        let id = parse_id(peer)?;
        let hints = self.hints.lock().unwrap().get(peer).cloned().unwrap_or_default();
        Ok(EndpointAddr::from_parts(id, hints.into_iter().map(TransportAddr::Ip)))
    }

    // ---- órdenes sobre envíos ----

    pub async fn send(self: &Arc<Self>, peer: &str, paths: Vec<PathBuf>) -> Result<String> {
        let peer_id = parse_id(peer)?;
        if peer_id == self.endpoint.id() {
            bail!("no puedes enviarte archivos a ti");
        }
        let peer = peer_id.to_string();
        let inputs = paths.clone();
        let source = tokio::task::spawn_blocking(move || disk::scan(&inputs)).await??;
        let layout = Layout::new(&source.files)?;
        let key = transfer_key(self.endpoint.id().as_bytes(), &source.files, &source.dirs);
        let id = format!("s-{key}-{}", &peer[..8]);

        let name = self.contact(&peer).map_or_else(|| peer[..8].to_string(), |c| c.name);
        let mut view = new_view(&id, Direction::Send, &peer, name);
        view.title = title_of(&source.files, &source.dirs);
        view.file_count = source.files.len();
        view.total = layout.total_bytes;
        view.paths = paths.clone();
        let stop = Arc::new(Stop::default());
        {
            let mut slots = self.slots.lock().unwrap();
            if slots.get(&id).is_some_and(|s| s.view.state.is_live()) {
                return Ok(id); // ya está en marcha
            }
            // Al reanudar, el cronómetro sigue donde estaba.
            if let Some(old) = slots.get(&id).filter(|s| s.view.state != State::Done) {
                view.elapsed_ms = old.view.elapsed_ms;
            }
            slots.insert(
                id.clone(),
                Slot { view: view.clone(), sources: paths, partial: None, stop: Some(stop.clone()), decision: None, since: None },
            );
        }
        self.emit(Event::Transfer { transfer: view });
        self.persist();
        tokio::spawn(self.clone().run_send(id.clone(), peer, Arc::new(source), Arc::new(layout), stop));
        Ok(id)
    }

    pub async fn resume(self: &Arc<Self>, id: &str) -> Result<()> {
        let (peer, sources) = {
            let slots = self.slots.lock().unwrap();
            let slot = slots.get(id).context("ese envío ya no existe")?;
            if slot.view.direction != Direction::Send {
                bail!("la reanudación se lanza desde quien envía");
            }
            if slot.view.state.is_live() {
                return Ok(());
            }
            (slot.view.peer_id.clone(), slot.sources.clone())
        };
        let new_id = self.send(&peer, sources).await?;
        // Si los archivos han cambiado es un envío distinto: se quita el viejo.
        if new_id != id {
            self.remove(id)?;
        }
        Ok(())
    }

    pub fn respond(&self, id: &str, accept: bool) -> Result<()> {
        let decision = self.slots.lock().unwrap().get_mut(id).and_then(|s| s.decision.take());
        let tx = decision.context("esa petición ya no está pendiente")?;
        tx.send(accept).map_err(|_| anyhow!("el otro equipo ha dejado de esperar"))
    }

    pub fn pause(&self, id: &str) {
        if let Some(slot) = self.slots.lock().unwrap().get(id)
            && slot.view.state.is_live()
            && let Some(stop) = &slot.stop
        {
            stop.trigger(CLOSE_PAUSED);
        }
    }

    pub fn cancel(&self, id: &str) {
        let partial = {
            let slots = self.slots.lock().unwrap();
            let Some(slot) = slots.get(id) else { return };
            if slot.view.state.is_live() {
                if let Some(stop) = &slot.stop {
                    stop.trigger(CLOSE_CANCELLED);
                }
                return;
            }
            if slot.view.state == State::Done {
                return;
            }
            slot.partial.clone()
        };
        if let Some(p) = partial {
            disk::discard(&p);
        }
        self.finish(id, State::Cancelled, None);
    }

    /// Quita un envío terminado o parado de la lista.
    pub fn remove(&self, id: &str) -> Result<()> {
        let slot = {
            let mut slots = self.slots.lock().unwrap();
            if slots.get(id).is_some_and(|s| s.view.state.is_live()) {
                bail!("cancélalo antes de quitarlo");
            }
            slots.remove(id)
        };
        if let Some(partial) = slot.and_then(|s| s.partial) {
            disk::discard(&partial);
        }
        self.persist();
        self.emit(Event::Removed { id: id.into() });
        Ok(())
    }

    /// Pausa lo que haya en marcha y cierra la red limpiamente.
    pub async fn shutdown(&self) {
        for slot in self.slots.lock().unwrap().values() {
            if let Some(stop) = &slot.stop {
                stop.trigger(CLOSE_PAUSED);
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        let _ = timeout(Duration::from_secs(3), self.endpoint.close()).await;
    }

    // ---- estado ----

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut TransferView)) {
        let view = {
            let mut slots = self.slots.lock().unwrap();
            let Some(slot) = slots.get_mut(id) else { return };
            change(&mut slot.view);
            let now = Instant::now();
            if let Some(since) = slot.since {
                slot.view.elapsed_ms += (now - since).as_millis() as u64;
            }
            slot.since = matches!(slot.view.state, State::Active | State::Finishing).then_some(now);
            slot.view.clone()
        };
        self.emit(Event::Transfer { transfer: view });
    }

    fn set_state(&self, id: &str, state: State, message: Option<String>) {
        self.update(id, |v| {
            v.state = state;
            v.message = message;
            if state != State::Active {
                v.speed = 0;
                v.eta_secs = None;
                v.limit = None;
            }
        });
        self.persist();
    }

    fn finish(&self, id: &str, state: State, message: Option<String>) {
        if let Some(slot) = self.slots.lock().unwrap().get_mut(id) {
            slot.decision = None;
            if matches!(state, State::Done | State::Cancelled) {
                slot.partial = None;
            }
        }
        self.set_state(id, state, message);
    }

    fn persist(&self) {
        let _one_at_a_time = self.saving.lock().unwrap();
        let records: Vec<Record> = {
            let slots = self.slots.lock().unwrap();
            let mut records: Vec<Record> = slots
                .values()
                .map(|s| Record { view: s.view.clone(), sources: s.sources.clone(), partial: s.partial.clone() })
                .collect();
            // Los que tienen algo a medias no se olvidan nunca.
            records.sort_by_key(|r| (r.partial.is_none() && !r.view.state.is_live(), std::cmp::Reverse(r.view.created)));
            records.truncate(MAX_HISTORY);
            records
        };
        if let Err(e) = self.store.save("history.json", &records) {
            tracing::warn!("no se ha guardado el historial: {e:#}");
        }
    }

    fn lock_for(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.locks.lock().unwrap().entry(id.into()).or_default().clone()
    }

    /// Refresca velocidad, ETA, ruta y cuello de botella cuatro veces por segundo.
    fn monitor(self: &Arc<Self>, id: String, meter: Arc<Meter>, conn: Connection) -> tokio::task::JoinHandle<()> {
        let engine = self.clone();
        tokio::spawn(async move {
            let mut speed = Speed::new(meter.done.load(std::sync::atomic::Ordering::Relaxed));
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            let mut n = 0u32;
            loop {
                tick.tick().await;
                n += 1;
                let done = meter.done.load(std::sync::atomic::Ordering::Relaxed);
                let (current, average) = speed.update(done);
                let (route, rtt) = net::route_of(&conn);
                let limit = (n % 4 == 0).then(|| meter.take_limit());
                engine.update(&id, |v| {
                    v.done = done.min(v.total);
                    v.average = average;
                    v.route = route.map(Into::into).or(v.route.take());
                    v.rtt_ms = rtt.or(v.rtt_ms);
                    if v.state == State::Active {
                        v.speed = current;
                        v.eta_secs = (current > 0).then(|| (v.total - v.done).div_ceil(current));
                        if let Some(l) = limit {
                            v.limit = l.map(Into::into);
                        }
                    }
                });
            }
        })
    }

    // ---- lado que envía ----

    async fn run_send(
        self: Arc<Self>,
        id: String,
        peer: String,
        source: Arc<Source>,
        layout: Arc<Layout>,
        stop: Arc<Stop>,
    ) {
        let lock = self.lock_for(&id);
        let _running = lock.lock().await;
        let mut retries = 0;
        let mut best = 0;
        let mut was_accepted = false;
        let outcome = loop {
            let attempt = self.send_attempt(&id, &peer, &source, &layout, &stop, &mut was_accepted);
            let outcome = attempt.await;
            let Outcome::Lost(why) = outcome else { break outcome };
            if !was_accepted {
                tracing::info!("no conecta: {why}");
                let waiting = self.slots.lock().unwrap().get(&id).is_some_and(|s| s.view.state == State::Waiting);
                break Outcome::Failed(if waiting {
                    "Se ha cortado antes de que lo aceptaran".into()
                } else {
                    "No se ha podido conectar. ¿Tiene Tirolina abierto el otro equipo?".into()
                });
            }
            let done = self.slots.lock().unwrap().get(&id).map_or(0, |s| s.view.done);
            if done > best {
                best = done;
                retries = 0;
            }
            retries += 1;
            if retries > MAX_RETRIES {
                break Outcome::Failed("Se ha perdido la conexión y no vuelve".into());
            }
            self.set_state(&id, State::Reconnecting, Some("Conexión cortada, reintentando".into()));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(u64::from(retries.min(12)))) => {}
                _ = stop.token.cancelled() => break stopped(&stop),
            }
        };
        let (state, message) = match outcome {
            Outcome::Done => (State::Done, None),
            Outcome::Rejected(r) => (State::Rejected, Some(r)),
            Outcome::Paused(m) => (State::Paused, m),
            Outcome::Cancelled(m) => (State::Cancelled, m),
            Outcome::Failed(m) | Outcome::Lost(m) => (State::Failed, Some(m)),
        };
        self.finish(&id, state, message);
    }

    async fn send_attempt(
        self: &Arc<Self>,
        id: &str,
        peer: &str,
        source: &Arc<Source>,
        layout: &Arc<Layout>,
        stop: &Arc<Stop>,
        was_accepted: &mut bool,
    ) -> Outcome {
        let addr = match self.address_of(peer) {
            Ok(a) => a,
            Err(e) => return Outcome::Failed(e.to_string()),
        };
        let connected = tokio::select! {
            c = timeout(Duration::from_secs(20), self.endpoint.connect(addr, ALPN_TRANSFER)) => c,
            _ = stop.token.cancelled() => return stopped(stop),
        };
        let conn = match connected {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => return Outcome::Lost(e.to_string()),
            Err(_) => return Outcome::Lost("tiempo de espera agotado".into()),
        };

        let mut monitor = None;
        let exchange = async {
            let (mut tx, mut rx) = conn.open_bi().await?;
            let offer = Offer {
                sender_name: self.settings().name,
                files: source.files.clone(),
                dirs: source.dirs.clone(),
            };
            write_frame(&mut tx, &offer).await?;
            self.set_state(id, State::Waiting, None);
            let have = match read_frame::<Reply>(&mut rx).await? {
                Reply::Accept { have } => Bitmap(have),
                Reply::Reject { reason } => return Ok(Outcome::Rejected(reason)),
                Reply::Error { message } => return Ok(Outcome::Failed(message)),
                Reply::Done => return Ok(Outcome::Done),
            };
            if have.0.len() != Bitmap::new(layout.chunk_count()).0.len() {
                bail!("respuesta incoherente");
            }
            *was_accepted = true;
            let already = (0..layout.chunk_count())
                .filter(|&c| have.get(c))
                .map(|c| u64::from(layout.locate(c).unwrap().2))
                .sum();
            let meter = Arc::new(Meter::default());
            meter.done.store(already, std::sync::atomic::Ordering::Relaxed);
            self.update(id, |v| {
                v.state = State::Active;
                v.done = already;
                v.message = None;
            });
            self.persist();
            monitor = Some(self.monitor(id.to_string(), meter.clone(), conn.clone()));

            let answer = read_frame::<Reply>(&mut rx);
            tokio::pin!(answer);
            let data = net::send_data(&conn, source.clone(), layout.clone(), have, meter);
            tokio::pin!(data);
            let reply = tokio::select! {
                reply = &mut answer => reply?,
                sent = &mut data => match sent {
                    Ok(()) => {
                        self.update(id, |v| v.done = v.total);
                        self.set_state(id, State::Finishing, None);
                        answer.await?
                    }
                    // Puede fallar un stream justo cuando el otro ya lo tiene todo.
                    Err(e) => match timeout(Duration::from_secs(2), &mut answer).await {
                        Ok(Ok(reply)) if !e.is::<SourceError>() => reply,
                        _ => return Err(e),
                    },
                },
            };
            anyhow::Ok(match reply {
                Reply::Done => Outcome::Done,
                Reply::Error { message } => Outcome::Failed(message),
                Reply::Reject { reason } => Outcome::Rejected(reason),
                Reply::Accept { .. } => Outcome::Failed("respuesta incoherente".into()),
            })
        };
        let result = tokio::select! {
            r = exchange => Some(r),
            _ = stop.token.cancelled() => None,
        };
        let outcome = match result {
            None => stopped(stop),
            Some(Ok(o)) => o,
            Some(Err(e)) => classify(&conn, stop, e),
        };
        if let Some(m) = monitor {
            m.abort();
        }
        match &outcome {
            Outcome::Done => {
                self.update(id, |v| v.done = v.total);
                net::close(&conn, CLOSE_DONE, "");
            }
            Outcome::Paused(_) => net::close(&conn, CLOSE_PAUSED, ""),
            Outcome::Cancelled(_) => net::close(&conn, CLOSE_CANCELLED, ""),
            Outcome::Failed(m) => net::close(&conn, CLOSE_ERROR, m),
            Outcome::Rejected(_) => net::close(&conn, CLOSE_DONE, ""),
            // Sin código: el receptor lo trata como un corte y espera.
            Outcome::Lost(_) => net::close(&conn, 99, ""),
        }
        outcome
    }

    // ---- lado que recibe ----

    async fn accept_loop(self: Arc<Self>) {
        // Tope de conexiones a medio saludo.
        let limiter = Arc::new(Semaphore::new(64));
        while let Some(incoming) = self.endpoint.accept().await {
            let Ok(permit) = limiter.clone().try_acquire_owned() else {
                incoming.refuse();
                continue;
            };
            let engine = self.clone();
            tokio::spawn(async move {
                let Ok(Ok(conn)) = timeout(Duration::from_secs(15), incoming).await else { return };
                let result = if conn.alpn() == ALPN_PING {
                    timeout(Duration::from_secs(10), engine.answer_ping(&conn))
                        .await
                        .unwrap_or(Ok(()))
                } else {
                    engine.receive(conn, permit).await
                };
                if let Err(e) = result {
                    tracing::debug!("conexión entrante: {e:#}");
                }
            });
        }
    }

    async fn receive(self: &Arc<Self>, conn: Connection, permit: tokio::sync::OwnedSemaphorePermit) -> Result<()> {
        let peer = conn.remote_id();
        let peer_s = peer.to_string();
        let settings = self.settings();
        let contact = self.contact(&peer_s);
        if settings.contacts_only && contact.is_none() {
            net::close(&conn, CLOSE_ERROR, "solo recibe de sus contactos");
            return Ok(());
        }
        let wait = Duration::from_secs(30);
        let (mut tx, mut rx) = timeout(wait, conn.accept_bi()).await??;
        let offer: Offer = timeout(wait, read_frame(&mut rx)).await??;
        drop(permit);

        let checked = Layout::new(&offer.files).and_then(|layout| {
            paths::check_set(offer.files.iter().map(|f| f.path.as_str()), offer.dirs.iter().map(String::as_str))?;
            if offer.files.len() + offer.dirs.len() == 0 || offer.dirs.len() > MAX_FILES {
                bail!("lista de archivos no válida");
            }
            Ok(layout)
        });
        let layout = match checked {
            Ok(l) => Arc::new(l),
            Err(e) => {
                write_frame(&mut tx, &Reply::Reject { reason: format!("{e:#}") }).await?;
                tx.finish()?;
                net::linger(&conn).await;
                return Ok(());
            }
        };

        let key = transfer_key(peer.as_bytes(), &offer.files, &offer.dirs);
        let id = format!("r-{key}-{}", &peer_s[..8]);
        // Si quedaba un intento anterior de este mismo envío, se corta.
        if let Some(stop) = self.slots.lock().unwrap().get(&id).and_then(|s| s.stop.clone()) {
            stop.trigger(CLOSE_PAUSED);
        }
        let lock = self.lock_for(&id);
        let _running = lock.lock().await;

        let stop = Arc::new(Stop::default());
        let name = contact.as_ref().map_or_else(
            || offer.sender_name.chars().filter(|c| !c.is_control()).take(60).collect(),
            |c| c.name.clone(),
        );
        let mut view = new_view(&id, Direction::Receive, &peer_s, name);
        view.title = title_of(&offer.files, &offer.dirs);
        view.file_count = offer.files.len();
        view.total = layout.total_bytes;

        let (decide, decided) = oneshot::channel();
        let (previous, auto) = {
            let mut slots = self.slots.lock().unwrap();
            let previous = slots.get(&id).and_then(|s| s.partial.clone()).filter(|p| p.is_dir());
            let auto = previous.is_some() || contact.as_ref().is_some_and(|c| c.auto_accept);
            if !auto {
                let asking = slots.values().filter(|s| s.view.state == State::Asking);
                let (all, mine) = asking.fold((0, 0), |(a, m), s| (a + 1, m + usize::from(s.view.peer_id == peer_s)));
                if all >= MAX_ASKING || mine >= MAX_ASKING_PER_PEER {
                    drop(slots);
                    net::close(&conn, CLOSE_ERROR, "tiene demasiadas peticiones pendientes");
                    return Ok(());
                }
                view.state = State::Asking;
            }
            if let Some(old) = slots.get(&id).filter(|s| s.view.state != State::Done) {
                view.elapsed_ms = old.view.elapsed_ms;
            }
            let slot = Slot {
                since: None,
                view: view.clone(),
                sources: vec![],
                partial: previous.clone(),
                stop: Some(stop.clone()),
                decision: (!auto).then_some(decide),
            };
            slots.insert(id.clone(), slot);
            (previous, auto)
        };
        self.emit(Event::Transfer { transfer: view });

        if !auto {
            let answer = tokio::select! {
                a = decided => a.ok(),
                _ = stop.token.cancelled() => (stop.code() == CLOSE_CANCELLED).then_some(false),
                _ = conn.closed() => None,
            };
            match answer {
                Some(true) => {}
                Some(false) => {
                    write_frame(&mut tx, &Reply::Reject { reason: "No lo ha aceptado".into() }).await?;
                    tx.finish()?;
                    self.finish(&id, State::Rejected, None);
                    net::linger(&conn).await;
                    return Ok(());
                }
                None => {
                    self.finish(&id, State::Cancelled, Some("El otro equipo ha dejado de esperar".into()));
                    return Ok(());
                }
            }
        }

        let download_dir = self.settings().download_dir;
        let root = previous.unwrap_or_else(|| Partial::location(&download_dir, &id));
        // Si la carpeta de descargas ha cambiado, se termina donde se empezó.
        let target = root
            .parent()
            .and_then(|p| p.parent())
            .map_or(download_dir, PathBuf::from);
        let prepared = {
            let (root, files, dirs, layout) = (root.clone(), offer.files, offer.dirs, (*layout).clone());
            tokio::task::spawn_blocking(move || {
                let partial = Partial::open(root, files, dirs, layout)?;
                partial.check_space()?;
                anyhow::Ok(partial)
            })
            .await?
        };
        let partial = match prepared {
            Ok(p) => Arc::new(p),
            Err(e) => {
                let message = format!("{e:#}");
                write_frame(&mut tx, &Reply::Error { message: message.clone() }).await?;
                tx.finish()?;
                self.finish(&id, State::Failed, Some(message));
                net::linger(&conn).await;
                return Ok(());
            }
        };
        if let Some(slot) = self.slots.lock().unwrap().get_mut(&id) {
            slot.partial = Some(root.clone());
        }
        let already = partial.bytes_done();
        let meter = Arc::new(Meter::default());
        meter.done.store(already, std::sync::atomic::Ordering::Relaxed);
        // Estado y avance a la vez: un aviso intermedio seguiría diciendo «pendiente».
        self.update(&id, |v| {
            v.state = State::Active;
            v.done = already;
            v.message = None;
        });
        self.persist();
        let have = partial.have.lock().unwrap().0.clone();
        write_frame(&mut tx, &Reply::Accept { have }).await?;

        let monitor = self.monitor(id.clone(), meter.clone(), conn.clone());
        let received = {
            let data = net::receive_data(&conn, partial.clone(), layout.clone(), meter.clone());
            tokio::pin!(data);
            tokio::select! {
                r = &mut data => r,
                _ = stop.token.cancelled() => {
                    net::close(&conn, stop.code(), "");
                    // Hay que esperar a que el escritor suelte los archivos.
                    data.await
                }
            }
        };
        monitor.abort();

        let outcome = match received {
            Ok(()) => {
                self.update(&id, |v| v.done = v.total);
                self.set_state(&id, State::Finishing, None);
                let partial = partial.clone();
                match tokio::task::spawn_blocking(move || partial.commit(&target)).await? {
                    Ok(saved) => {
                        self.update(&id, |v| v.paths = saved);
                        Outcome::Done
                    }
                    Err(e) => Outcome::Failed(format!("{e:#}")),
                }
            }
            Err(e) => classify(&conn, &stop, e),
        };
        match outcome {
            Outcome::Done => {
                self.finish(&id, State::Done, None);
                write_frame(&mut tx, &Reply::Done).await?;
                tx.finish()?;
                net::linger(&conn).await;
            }
            Outcome::Cancelled(m) => {
                net::close(&conn, CLOSE_CANCELLED, "");
                disk::discard(&root);
                self.finish(&id, State::Cancelled, m);
            }
            Outcome::Paused(m) => {
                net::close(&conn, CLOSE_PAUSED, "");
                self.finish(&id, State::Paused, m);
            }
            Outcome::Failed(m) => {
                net::close(&conn, CLOSE_ERROR, &m);
                self.finish(&id, State::Failed, Some(m));
            }
            Outcome::Lost(why) => {
                tracing::info!("recepción cortada: {why}");
                self.finish(&id, State::Paused, Some("Se ha cortado; sigue solo cuando vuelva".into()));
            }
            Outcome::Rejected(_) => {}
        }
        Ok(())
    }

    // ---- presencia ----

    fn set_presence(&self, id: &str, online: bool, name: Option<String>) {
        let changed = self.presence.lock().unwrap().insert(id.into(), online) != Some(online);
        if changed {
            self.emit(Event::Presence { id: id.into(), online, name });
        }
    }

    async fn answer_ping(&self, conn: &Connection) -> Result<()> {
        let peer = conn.remote_id().to_string();
        let known = self.contact(&peer).is_some();
        if self.settings().contacts_only && !known {
            return Ok(());
        }
        let (mut tx, mut rx) = conn.accept_bi().await?;
        let hello: Hello = read_frame(&mut rx).await?;
        write_frame(&mut tx, &Hello { name: self.settings().name }).await?;
        tx.finish()?;
        if known {
            self.set_presence(&peer, true, Some(hello.name));
        }
        net::linger(conn).await;
        Ok(())
    }

    async fn ping(self: Arc<Self>, peer: String) {
        let attempt = async {
            let conn = self.endpoint.connect(self.address_of(&peer)?, ALPN_PING).await?;
            let (mut tx, mut rx) = conn.open_bi().await?;
            write_frame(&mut tx, &Hello { name: self.settings().name }).await?;
            tx.finish()?;
            let hello: Hello = read_frame(&mut rx).await?;
            net::close(&conn, CLOSE_DONE, "");
            anyhow::Ok(hello.name)
        };
        match timeout(Duration::from_secs(8), attempt).await {
            Ok(Ok(name)) => self.set_presence(&peer, true, Some(name)),
            _ => self.set_presence(&peer, false, None),
        }
    }

    async fn presence_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        while !self.endpoint.is_closed() {
            tick.tick().await;
            for contact in self.contacts() {
                tokio::spawn(self.clone().ping(contact.id));
            }
        }
    }
}
