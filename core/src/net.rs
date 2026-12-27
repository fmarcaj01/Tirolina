//! Envío y recepción sobre una conexión ya abierta.

use std::{
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail};
use bytes::Bytes;
use iroh::{
    TransportAddr,
    endpoint::{Connection, RecvStream, VarInt},
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::{
    disk::{self, Partial, Source},
    protocol::{Bitmap, CHUNK_SIZE, ChunkHeader, Layout},
};

/// Streams de datos en paralelo.
const STREAMS: usize = 8;
/// Bloques en cola entre disco y red (48 MB): es el freno que evita que la RAM
/// se dispare cuando un lado es más rápido que el otro.
const QUEUE: usize = 12;

/// Orden de parar, con el motivo (un código `CLOSE_*`).
#[derive(Default)]
pub struct Stop {
    pub token: CancellationToken,
    code: AtomicU32,
}

impl Stop {
    pub fn trigger(&self, code: u32) {
        if !self.token.is_cancelled() {
            self.code.store(code, Ordering::SeqCst);
            self.token.cancel();
        }
    }
    pub fn code(&self) -> u32 {
        self.code.load(Ordering::SeqCst)
    }
}

/// Contadores que lee el monitor mientras se transfiere.
#[derive(Default)]
pub struct Meter {
    pub done: AtomicU64,
    /// Veces que se ha mirado la cola y veces que mandaba el disco.
    samples: AtomicU32,
    disk_bound: AtomicU32,
}

impl Meter {
    fn sample(&self, disk_is_slow: bool) {
        self.samples.fetch_add(1, Ordering::Relaxed);
        if disk_is_slow {
            self.disk_bound.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Qué ha frenado desde la última consulta.
    pub fn take_limit(&self) -> Option<&'static str> {
        let total = self.samples.swap(0, Ordering::Relaxed);
        let disk = self.disk_bound.swap(0, Ordering::Relaxed);
        (total >= 2).then_some(if disk * 2 > total { "disco" } else { "red" })
    }
}

pub fn route_of(conn: &Connection) -> (Option<&'static str>, Option<u64>) {
    for path in conn.paths().iter() {
        if !path.is_selected() {
            continue;
        }
        let route = match path.remote_addr() {
            TransportAddr::Ip(addr) => {
                if is_local(addr.ip()) { "lan" } else { "directo" }
            }
            a if a.is_relay() => "relay",
            _ => "directo",
        };
        return (Some(route), Some(path.rtt().as_millis() as u64));
    }
    (None, None)
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => is_local(IpAddr::V4(v4)),
            None => v.is_loopback() || v.is_unicast_link_local() || v.is_unique_local(),
        },
    }
}

/// Reparte los bloques que faltan entre varios streams. Termina cuando todo
/// está entregado a QUIC (no necesariamente ya en el disco del otro).
pub async fn send_data(
    conn: &Connection,
    source: Arc<Source>,
    layout: Arc<Layout>,
    have: Bitmap,
    meter: Arc<Meter>,
) -> Result<()> {
    let (tx, rx) = flume::bounded::<(ChunkHeader, Bytes)>(QUEUE);
    let reader = {
        let (source, layout) = (source.clone(), layout.clone());
        tokio::task::spawn_blocking(move || disk::read_chunks(&source, &layout, &have, tx))
    };
    let mut streams = JoinSet::new();
    for _ in 0..STREAMS {
        let (conn, rx, meter) = (conn.clone(), rx.clone(), meter.clone());
        streams.spawn(async move {
            let mut stream = conn.open_uni().await?;
            loop {
                // Si la cola está vacía al pedir, es el disco el que no llega.
                meter.sample(rx.is_empty());
                let Ok((header, body)) = rx.recv_async().await else { break };
                stream.write_all(&header.encode()).await?;
                let len = body.len() as u64;
                stream.write_chunk(body).await?;
                meter.done.fetch_add(len, Ordering::Relaxed);
            }
            stream.finish()?;
            anyhow::Ok(())
        });
    }
    drop(rx);
    let mut failure = None;
    while let Some(result) = streams.join_next().await {
        if let Err(e) = result.map_err(anyhow::Error::from).and_then(|r| r) {
            failure.get_or_insert(e);
            streams.abort_all();
        }
    }
    // El lector manda: si el archivo ha fallado, ese es el error que importa.
    reader.await?.map_err(|e| anyhow!(SourceError(format!("{e:#}"))))?;
    match failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Error del archivo de origen: reintentar no sirve.
#[derive(Debug)]
pub struct SourceError(pub String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SourceError {}

/// Error del disco del receptor: tampoco.
#[derive(Debug)]
pub struct DiskError(pub String);

impl std::fmt::Display for DiskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for DiskError {}

async fn receive_stream(
    mut stream: RecvStream,
    layout: Arc<Layout>,
    tx: flume::Sender<(ChunkHeader, Vec<u8>)>,
    meter: Arc<Meter>,
) -> Result<()> {
    loop {
        let mut head = [0u8; ChunkHeader::SIZE];
        match stream.read(&mut head).await? {
            None => return Ok(()),
            Some(mut got) => {
                while got < head.len() {
                    got += stream
                        .read(&mut head[got..])
                        .await?
                        .ok_or_else(|| anyhow!("bloque cortado"))?;
                }
            }
        }
        let header = ChunkHeader::decode(&head);
        let expected = layout.locate(header.index).map(|(_, _, len)| len);
        if expected != Some(header.len) || u64::from(header.len) > CHUNK_SIZE {
            bail!("bloque no válido");
        }
        let mut body = vec![0; header.len as usize];
        stream.read_exact(&mut body).await?;
        if blake3::hash(&body).as_bytes() != &header.hash {
            bail!("un bloque ha llegado corrupto");
        }
        // Cola llena = el disco no da abasto.
        meter.sample(tx.is_full());
        if tx.send_async((header, body)).await.is_err() {
            return Ok(()); // el escritor ha terminado o ha fallado
        }
    }
}

/// Recibe hasta que no falte ningún bloque.
pub async fn receive_data(conn: &Connection, partial: Arc<Partial>, layout: Arc<Layout>, meter: Arc<Meter>) -> Result<()> {
    let (tx, rx) = flume::bounded::<(ChunkHeader, Vec<u8>)>(QUEUE);
    let writer = {
        let (partial, meter) = (partial.clone(), meter.clone());
        tokio::task::spawn_blocking(move || {
            partial.write_chunks(rx, |n| {
                meter.done.fetch_add(n, Ordering::Relaxed);
            })
        })
    };
    tokio::pin!(writer);
    let mut streams = JoinSet::new();
    let mut tx = Some(tx);
    let mut net_error: Option<anyhow::Error> = None;
    let written = loop {
        tokio::select! {
            result = &mut writer => break result?,
            stream = conn.accept_uni(), if tx.is_some() => match stream {
                Ok(stream) if streams.len() < STREAMS * 2 => {
                    let tx = tx.clone().expect("comprobado arriba");
                    streams.spawn(receive_stream(stream, layout.clone(), tx, meter.clone()));
                }
                Ok(_) => { net_error = Some(anyhow!("demasiados streams")); tx = None; streams.abort_all(); }
                Err(e) => { net_error.get_or_insert(e.into()); tx = None; }
            },
            Some(done) = streams.join_next() => {
                if let Err(e) = done.map_err(anyhow::Error::from).and_then(|r| r)
                    && !matches!(net_error, Some(_))
                {
                    net_error = Some(e);
                    tx = None;
                    streams.abort_all();
                }
            }
        }
    };
    streams.abort_all();
    // Si el escritor acabó bien, está todo aunque la conexión se haya cerrado.
    match written {
        Ok(()) => Ok(()),
        Err(e) => match net_error {
            Some(n) => Err(n),
            None => Err(anyhow!(DiskError(format!("{e:#}")))),
        },
    }
}

pub fn close(conn: &Connection, code: u32, reason: &str) {
    let mut end = reason.len().min(200);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    conn.close(VarInt::from_u32(code), &reason.as_bytes()[..end]);
}

/// Espera a que el otro lea lo último y cierre, sin quedarse colgado.
pub async fn linger(conn: &Connection) {
    let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
}

/// Velocidad sobre una ventana corta, para que el ETA no baile.
pub struct Speed {
    window: std::collections::VecDeque<(Instant, u64)>,
    start: (Instant, u64),
}

impl Speed {
    pub fn new(done: u64) -> Self {
        let now = Instant::now();
        Self { window: [(now, done)].into(), start: (now, done) }
    }

    pub fn update(&mut self, done: u64) -> (u64, u64) {
        let now = Instant::now();
        self.window.push_back((now, done));
        while self.window.len() > 2 && now - self.window[1].0 > Duration::from_secs(3) {
            self.window.pop_front();
        }
        let rate = |from: (Instant, u64)| {
            let secs = (now - from.0).as_secs_f64();
            if secs > 0.0 { (done.saturating_sub(from.1) as f64 / secs) as u64 } else { 0 }
        };
        (rate(self.window[0]), rate(self.start))
    }
}
