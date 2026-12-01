//! Núcleo do Silli para celular.
//!
//! Os formatos e a autenticação são os MESMOS arquivos do app do Windows (incluídos por caminho):
//! uma mudança no protocolo vale para os dois lados, sem cópia para ficar desatualizada.

#[allow(dead_code)]
#[path = "../../tela/src/aperto.rs"]
pub mod aperto;
#[allow(dead_code)]
#[path = "../../tela/src/entrada.rs"]
pub mod entrada;
#[allow(dead_code)]
#[path = "../../tela/src/quadro.rs"]
pub mod quadro;
#[allow(dead_code)]
#[path = "../../tela/src/qualidade.rs"]
pub mod qualidade;
#[allow(dead_code)]
#[path = "../../tela/src/rtp.rs"]
pub mod rtp;

pub mod motor;
pub mod redes;
#[cfg(any(test, feature = "simulador"))]
pub mod simulador;

#[cfg(target_os = "android")]
mod android;

pub mod config {
    pub fn aleatorio<const N: usize>() -> [u8; N] {
        let mut b = [0u8; N];
        getrandom::fill(&mut b).expect("gerador aleatório do sistema");
        b
    }
}
