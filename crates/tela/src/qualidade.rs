//! Qualidade da imagem, escolhida por quem vê (`CMD_QUALIDADE`, arg = posição em `NIVEIS`).
//! O PC acessado aplica e confirma com a mensagem `QUALIDADE:<nível>`; versões antigas ignoram o
//! comando e não confirmam. O nível 0 é o padrão, igual ao das versões antigas.

pub struct Nivel {
    pub nome: &'static str,
    pub mbps: f64,
    pub fps: u32,
}

const fn nivel_de(nome: &'static str, mbps: f64, fps: u32) -> Nivel {
    Nivel { nome, mbps, fps }
}

/// A ordem é parte do protocolo (e a mesma lista está em `Nativo.kt`): só acrescentar no fim.
pub const NIVEIS: [Nivel; 4] = [
    nivel_de("Máxima", 20.0, 60),
    nivel_de("Alta", 10.0, 60),
    nivel_de("Média", 5.0, 30),
    nivel_de("Econômica", 2.0, 30),
];

const PREFIXO: &str = "QUALIDADE:";

pub fn nivel(n: u16) -> Option<&'static Nivel> {
    NIVEIS.get(n as usize)
}

pub fn confirmacao(n: u16) -> String {
    format!("{PREFIXO}{n}")
}

/// None = outra mensagem. Some(None) = confirmação de um nível que esta versão não conhece.
pub fn le_confirmacao(mensagem: &str) -> Option<Option<u8>> {
    let n = mensagem.strip_prefix(PREFIXO)?;
    Some(n.parse().ok().filter(|&n: &u8| nivel(n.into()).is_some()))
}

impl Nivel {
    /// Gasto com a tela mudando o tempo todo. O 1,12 é o reparo (FEC) e os cabeçalhos, medido.
    pub fn mb_por_minuto(&self) -> u32 {
        (self.mbps * 1.12 * 60.0 / 8.0).round() as u32
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn confirmacao_ida_e_volta() {
        for n in 0..NIVEIS.len() as u16 {
            assert_eq!(le_confirmacao(&confirmacao(n)), Some(Some(n as u8)));
        }
        assert_eq!(le_confirmacao("QUALIDADE:4"), Some(None));
        assert_eq!(le_confirmacao("QUALIDADE:x"), Some(None));
        assert_eq!(le_confirmacao("VIDEO:60 qps"), None);
        assert!(nivel(4).is_none());
    }

    #[test]
    fn nivel_zero_e_o_padrao_antigo_e_os_outros_gastam_menos() {
        assert_eq!((NIVEIS[0].mbps, NIVEIS[0].fps), (20.0, 60));
        assert!(NIVEIS.windows(2).all(|n| n[1].mbps < n[0].mbps));
        assert_eq!(NIVEIS[0].mb_por_minuto(), 168);
    }
}
