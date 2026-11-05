//! Transporte do Silli.
//!
//! - `pacote`: formato dos pacotes no fio.
//! - `fec`: fatia um quadro em pedaços + pedaços de reparo (Reed-Solomon).
//! - `montador`: junta os pedaços do outro lado, recupera o que faltou e entrega os quadros EM ORDEM.
//! - `controle`: decide a taxa de envio olhando o ATRASO da fila (não só a perda).
//! - `relogio`: relógio monotônico em µs e a base mínima de atraso.

pub mod cifra;
pub mod controle;
pub mod emissor;
pub mod fec;
pub mod montador;
pub mod pacote;
pub mod receptor;
pub mod relogio;
