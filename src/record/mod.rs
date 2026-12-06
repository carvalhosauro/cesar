//! Gravação de tela do agente: núcleo puro (estados, tamanho, arquivo).

pub mod encoder;
pub mod size;
pub mod state;

pub use size::{fit, output_path, unique_path};
pub use state::{FPS, MAX_SECONDS, Recorder, State};
