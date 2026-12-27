//! Cliente de consola para probar el motor y medir velocidad sin interfaz.
//!
//!   tirolina-cli recibir <carpeta-datos> <descargas>          acepta todo lo que llegue
//!   tirolina-cli enviar  <carpeta-datos> <ID> <ruta>...       envía y espera a que termine
//!
//! Variables opcionales: `TIROLINA_AISLADO=1` (sin internet ni descubrimiento),
//! `TIROLINA_DIRECCION=ip:puerto` (dirección fija del otro equipo).

use std::{io::Write, path::PathBuf, time::Instant};

use anyhow::{Context, Result, bail};
use tirolina_core::{Engine, Event, Options, State};

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        bail!("uso: tirolina-cli recibir <datos> <descargas> | enviar <datos> <ID> <ruta>...");
    }
    let sending = args[0] == "enviar";
    let data_dir = std::path::absolute(&args[1])?;
    let download_dir = std::path::absolute(if sending { "descargas" } else { &args[2] })?;
    let (engine, mut events) = Engine::start(Options {
        data_dir,
        download_dir,
        name: "consola".into(),
        isolated: std::env::var_os("TIROLINA_AISLADO").is_some(),
    })
    .await?;
    let port = engine.local_addrs().iter().find(|a| a.is_ipv4()).context("sin puerto")?.port();
    println!("ID {}", engine.id());
    println!("PUERTO {port}");
    std::io::stdout().flush()?;

    if sending {
        let peer = &args[2];
        if let Ok(addr) = std::env::var("TIROLINA_DIRECCION") {
            engine.add_address_hint(peer, addr.parse()?);
        }
        let started = Instant::now();
        engine.send(peer, args[3..].iter().map(PathBuf::from).collect()).await?;
        run(&engine, &mut events, false).await?;
        println!("TOTAL {:.2} s", started.elapsed().as_secs_f64());
        engine.shutdown().await;
    } else {
        run(&engine, &mut events, true).await?;
    }
    Ok(())
}

async fn run(
    engine: &std::sync::Arc<Engine>,
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
    forever: bool,
) -> Result<()> {
    let mut printed = Instant::now();
    let mut last_state = None;
    while let Some(event) = events.recv().await {
        let Event::Transfer { transfer: t } = event else { continue };
        if t.state == State::Asking {
            engine.respond(&t.id, true)?;
        }
        if last_state != Some(t.state) || printed.elapsed().as_millis() > 500 {
            printed = Instant::now();
            last_state = Some(t.state);
            println!(
                "{:?} {:.1}% {:.0} MB/s media {:.0} MB/s ruta={} freno={} {}",
                t.state,
                t.done as f64 * 100.0 / t.total.max(1) as f64,
                t.speed as f64 / 1e6,
                t.average as f64 / 1e6,
                t.route.as_deref().unwrap_or("-"),
                t.limit.as_deref().unwrap_or("-"),
                t.message.as_deref().unwrap_or(""),
            );
        }
        if !forever && !t.state.is_live() {
            if t.state != State::Done {
                bail!("no se ha completado: {}", t.message.unwrap_or_default());
            }
            break;
        }
    }
    Ok(())
}
