//! Pruebas de extremo a extremo: dos motores reales hablando por QUIC.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr, endpoint::presets};
use tirolina_core::{
    Contact, Engine, Event, Options, State, TransferView,
    protocol::{ALPN_TRANSFER, ChunkHeader, FileEntry, Offer, Reply, read_frame, write_frame},
};
use tokio::sync::mpsc::UnboundedReceiver;

struct Node {
    engine: Arc<Engine>,
    events: UnboundedReceiver<Event>,
    dir: PathBuf,
}

fn tmp(name: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

async fn node(dir: PathBuf) -> Node {
    let (engine, events) = Engine::start(Options {
        data_dir: dir.join("data"),
        download_dir: dir.join("down"),
        name: dir.file_name().unwrap().to_string_lossy().into(),
        isolated: true,
    })
    .await
    .unwrap();
    Node { engine, events, dir }
}

fn loopback(engine: &Engine) -> std::net::SocketAddr {
    let port = engine.local_addrs().iter().find(|a| a.is_ipv4()).unwrap().port();
    ([127, 0, 0, 1], port).into()
}

async fn pair(name: &str) -> (Node, Node) {
    let root = tmp(name);
    let a = node(root.join("a")).await;
    let b = node(root.join("b")).await;
    a.engine.add_address_hint(&b.engine.id(), loopback(&b.engine));
    (a, b)
}

async fn wait(node: &mut Node, what: impl Fn(&TransferView) -> bool) -> TransferView {
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            if let Some(Event::Transfer { transfer }) = node.events.recv().await
                && what(&transfer)
            {
                return transfer;
            }
        }
    })
    .await
    .expect("el evento esperado no ha llegado")
}

/// Contenido pseudoaleatorio reproducible.
fn write_random(path: &Path, size: usize, seed: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = vec![0; size];
    let mut h = blake3::Hasher::new();
    h.update(seed.as_bytes());
    h.finalize_xof().fill(&mut out);
    fs::write(path, out).unwrap();
}

fn same(a: &Path, b: &Path) {
    let (x, y) = (fs::read(a).unwrap(), fs::read(b).unwrap());
    assert_eq!(x.len(), y.len(), "tamaño de {}", b.display());
    assert!(blake3::hash(&x) == blake3::hash(&y), "contenido de {}", b.display());
}

#[tokio::test(flavor = "multi_thread")]
async fn carpeta_completa_llega_identica() {
    let (mut a, mut b) = pair("carpeta").await;
    let src = a.dir.join("src/Proyecto año");
    let files = [
        ("grande.bin", 60 << 20),
        ("justo.bin", 8 << 20),
        ("vacio.txt", 0),
        ("sub/uno.txt", 1),
        ("sub/más/ñandú (1).dat", 5_000_000),
    ];
    for (name, size) in files {
        write_random(&src.join(name), size, name);
    }
    fs::create_dir_all(src.join("carpeta vacía")).unwrap();
    for i in 0..300 {
        write_random(&src.join(format!("muchos/{i}.txt")), 100 + i, &i.to_string());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", src.join("enlace")).unwrap();

    a.engine.send(&b.engine.id(), vec![src.clone()]).await.unwrap();
    let offer = wait(&mut b, |t| t.state == State::Asking).await;
    assert_eq!(offer.title, "Proyecto año");
    assert_eq!(offer.file_count, 305);
    b.engine.respond(&offer.id, true).unwrap();
    let next = wait(&mut b, |_| true).await;
    assert_ne!(next.state, State::Asking, "no se puede volver a preguntar");
    let got = wait(&mut b, |t| !t.state.is_live()).await;
    assert_eq!(got.state, State::Done, "{:?}", got.message);
    let sent = wait(&mut a, |t| !t.state.is_live()).await;
    assert_eq!(sent.state, State::Done, "{:?}", sent.message);
    assert_eq!(sent.done, sent.total);

    let out = b.dir.join("down/Proyecto año");
    for (name, _) in files {
        same(&src.join(name), &out.join(name));
    }
    for i in 0..300 {
        same(&src.join(format!("muchos/{i}.txt")), &out.join(format!("muchos/{i}.txt")));
    }
    assert!(out.join("carpeta vacía").is_dir());
    assert!(out.join("enlace").symlink_metadata().is_err(), "los enlaces no se envían");
    assert!(!b.dir.join("down/.tirolina-parcial").exists());
    let mtime = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
    assert_eq!(mtime(&src.join("grande.bin")), mtime(&out.join("grande.bin")));

    // Un segundo envío de lo mismo no pisa el primero.
    a.engine.send(&b.engine.id(), vec![src.clone()]).await.unwrap();
    let offer = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&offer.id, true).unwrap();
    assert_eq!(wait(&mut b, |t| !t.state.is_live()).await.state, State::Done);
    same(&src.join("justo.bin"), &b.dir.join("down/Proyecto año (2)/justo.bin"));
}

#[tokio::test(flavor = "multi_thread")]
async fn rechazar_no_escribe_nada() {
    let (mut a, mut b) = pair("rechazo").await;
    let file = a.dir.join("x.bin");
    write_random(&file, 1 << 20, "x");
    a.engine.send(&b.engine.id(), vec![file]).await.unwrap();
    let offer = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&offer.id, false).unwrap();
    assert_eq!(wait(&mut a, |t| !t.state.is_live()).await.state, State::Rejected);
    assert!(!b.dir.join("down").exists());
}

/// Espera a que la recepción vaya por la mitad, más o menos.
async fn until_partway(node: &mut Node) -> TransferView {
    wait(node, |t| t.state == State::Active && t.done > t.total / 10).await
}

#[tokio::test(flavor = "multi_thread")]
async fn pausa_y_reanudacion_sin_repetir_bloques() {
    let (mut a, mut b) = pair("pausa").await;
    let file = a.dir.join("video.mkv");
    write_random(&file, 700 << 20, "video");
    a.engine.send(&b.engine.id(), vec![file.clone()]).await.unwrap();
    let offer = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&offer.id, true).unwrap();
    until_partway(&mut b).await;
    b.engine.pause(&offer.id);
    let paused = wait(&mut b, |t| !t.state.is_live()).await;
    assert_eq!(paused.state, State::Paused, "la prueba necesita pillarlo a medias");
    let sent = wait(&mut a, |t| !t.state.is_live()).await;
    assert_eq!(sent.state, State::Paused, "{:?}", sent.message);
    assert!(b.dir.join("down/.tirolina-parcial").exists());
    assert!(!b.dir.join("down/video.mkv").exists(), "nada a medias en el destino");

    a.engine.resume(&sent.id).await.unwrap();
    // Ya lo había aceptado: no vuelve a preguntar y arranca donde estaba.
    let resumed = wait(&mut b, |t| t.state == State::Active || t.state == State::Asking).await;
    assert_eq!(resumed.state, State::Active);
    assert!(resumed.done > 0 && resumed.done >= paused.done.saturating_sub(64 << 20), "{}", resumed.done);
    assert_eq!(wait(&mut b, |t| !t.state.is_live()).await.state, State::Done);
    assert_eq!(wait(&mut a, |t| !t.state.is_live()).await.state, State::Done);
    same(&file, &b.dir.join("down/video.mkv"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_borra_lo_parcial() {
    let (a, mut b) = pair("cancelar").await;
    let file = a.dir.join("copia.rar");
    write_random(&file, 700 << 20, "rar");
    let id = a.engine.send(&b.engine.id(), vec![file]).await.unwrap();
    let offer = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&offer.id, true).unwrap();
    until_partway(&mut b).await;
    a.engine.cancel(&id);
    let got = wait(&mut b, |t| !t.state.is_live()).await;
    assert_eq!(got.state, State::Cancelled, "{:?}", got.message);
    assert!(!b.dir.join("down/.tirolina-parcial").exists());
    assert!(!b.dir.join("down/copia.rar").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn contacto_de_confianza_no_pregunta() {
    let (a, mut b) = pair("confianza").await;
    b.engine
        .save_contact(Contact { id: a.engine.id(), name: "Curro".into(), auto_accept: true })
        .unwrap();
    let file = a.dir.join("app.exe");
    write_random(&file, 10 << 20, "exe");
    a.engine.send(&b.engine.id(), vec![file.clone()]).await.unwrap();
    let got = wait(&mut b, |t| !t.state.is_live() || t.state == State::Asking).await;
    assert_eq!(got.state, State::Done);
    assert_eq!(got.peer_name, "Curro");
    same(&file, &b.dir.join("down/app.exe"));
}

// ---- un cliente malicioso que habla el protocolo a mano ----

async fn raw_offer(
    victim: &Node,
    offer: &Offer,
) -> (Endpoint, iroh::endpoint::Connection, iroh::endpoint::SendStream, iroh::endpoint::RecvStream) {
    let ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(
        victim.engine.id().parse().unwrap(),
        [TransportAddr::Ip(loopback(&victim.engine))],
    );
    let conn = ep.connect(addr, ALPN_TRANSFER).await.unwrap();
    let (mut tx, rx) = conn.open_bi().await.unwrap();
    write_frame(&mut tx, offer).await.unwrap();
    (ep, conn, tx, rx)
}

fn offer_of(path: &str, size: u64) -> Offer {
    Offer {
        sender_name: "malo".into(),
        files: vec![FileEntry { path: path.into(), size, mtime: 0 }],
        dirs: vec![],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rutas_maliciosas_se_rechazan() {
    let b = node(tmp("malicioso")).await;
    for path in ["../fuera.txt", "/tmp/fuera.txt", "a/../../fuera.txt", "C:\\x.txt", "CON", ".."] {
        let (_ep, _conn, _tx, mut rx) = raw_offer(&b, &offer_of(path, 4)).await;
        let reply: Reply = read_frame(&mut rx).await.unwrap();
        assert!(matches!(reply, Reply::Reject { .. }), "{path}: {reply:?}");
    }
    assert!(b.engine.transfers().is_empty());
    assert!(!b.dir.join("down").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn bloque_corrupto_se_detecta() {
    let mut b = node(tmp("corrupto")).await;
    let (_ep, conn, _tx, mut rx) = raw_offer(&b, &offer_of("dato.bin", 4)).await;
    let ask = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&ask.id, true).unwrap();
    assert!(matches!(read_frame::<Reply>(&mut rx).await.unwrap(), Reply::Accept { .. }));
    let mut data = conn.open_uni().await.unwrap();
    let header = ChunkHeader { index: 0, len: 4, hash: *blake3::hash(b"bien").as_bytes() };
    data.write_all(&header.encode()).await.unwrap();
    data.write_all(b"MAL!").await.unwrap();
    data.finish().unwrap();
    wait(&mut b, |t| !t.state.is_live()).await;
    assert!(!b.dir.join("down/dato.bin").exists(), "nunca se publica un archivo corrupto");
}

#[tokio::test(flavor = "multi_thread")]
async fn tamano_que_no_cabe_falla_al_empezar() {
    let mut b = node(tmp("sinsitio")).await;
    let (_ep, _conn, _tx, mut rx) = raw_offer(&b, &offer_of("enorme.bin", 200 << 40)).await;
    let ask = wait(&mut b, |t| t.state == State::Asking).await;
    b.engine.respond(&ask.id, true).unwrap();
    let reply: Reply = read_frame(&mut rx).await.unwrap();
    let Reply::Error { message } = reply else { panic!("{reply:?}") };
    assert!(message.contains("sitio"), "{message}");
}
