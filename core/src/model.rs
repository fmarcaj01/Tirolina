//! Lo que ve la interfaz.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Send,
    Receive,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Buscando al otro equipo.
    Connecting,
    /// Oferta enviada, falta que la acepten.
    Waiting,
    /// Nos ofrecen algo y falta decidir.
    Asking,
    Active,
    /// Todo enviado, el receptor está guardando.
    Finishing,
    Reconnecting,
    Done,
    Paused,
    Rejected,
    Cancelled,
    Failed,
}

impl State {
    pub fn is_live(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Waiting | Self::Asking | Self::Active | Self::Finishing | Self::Reconnecting
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferView {
    pub id: String,
    pub direction: Direction,
    pub peer_id: String,
    pub peer_name: String,
    pub title: String,
    pub file_count: usize,
    pub total: u64,
    pub done: u64,
    /// Bytes por segundo.
    pub speed: u64,
    /// Velocidad media de lo transferido en el último intento.
    pub average: u64,
    pub eta_secs: Option<u64>,
    pub state: State,
    pub message: Option<String>,
    /// "lan", "directo" o "relay".
    pub route: Option<String>,
    pub rtt_ms: Option<u64>,
    /// "disco" o "red".
    pub limit: Option<String>,
    /// Dónde ha quedado lo recibido (o el origen de lo enviado).
    pub paths: Vec<PathBuf>,
    pub created: u64,
    /// Tiempo transfiriendo (sin contar esperas ni pausas).
    #[serde(default)]
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Transfer { transfer: TransferView },
    Removed { id: String },
    Presence { id: String, online: bool, name: Option<String> },
}
