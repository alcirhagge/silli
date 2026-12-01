//! Cabeçalho que o Silli põe na frente de cada quadro de vídeo (12 bytes):
//!   0..2 "SQ" · 2 versão · 3 codec · 4 bandeiras (bit 0 = quadro-chave) · 5 monitor mostrado
//!   6..8 largura · 8..10 altura · 10 quantos monitores o PC tem · 11 reservado

use crate::rtp::Codec;

pub const MAGIA: [u8; 2] = *b"SQ";
pub const VERSAO: u8 = 1;
pub const TAM: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CabQuadro {
    pub codec: Codec,
    pub chave: bool,
    pub largura: u16,
    pub altura: u16,
    pub monitor: u8,
    pub monitores: u8,
}

pub fn embala(c: CabQuadro, dados: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(TAM + dados.len());
    v.extend_from_slice(&MAGIA);
    v.push(VERSAO);
    v.push(c.codec as u8);
    v.push(c.chave as u8);
    v.push(c.monitor);
    v.extend_from_slice(&c.largura.to_le_bytes());
    v.extend_from_slice(&c.altura.to_le_bytes());
    v.push(c.monitores);
    v.push(0);
    v.extend_from_slice(dados);
    v
}

pub fn desembala(b: &[u8]) -> Option<(CabQuadro, &[u8])> {
    if b.len() < TAM || b[0..2] != MAGIA || b[2] != VERSAO {
        return None;
    }
    let c = CabQuadro {
        codec: Codec::de(b[3])?,
        chave: b[4] & 1 != 0,
        monitor: b[5],
        largura: u16::from_le_bytes([b[6], b[7]]),
        altura: u16::from_le_bytes([b[8], b[9]]),
        monitores: b[10],
    };
    Some((c, &b[TAM..]))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let c = CabQuadro {
            codec: Codec::Hevc,
            chave: true,
            largura: 1920,
            altura: 1080,
            monitor: 1,
            monitores: 2,
        };
        let v = embala(c, &[1, 2, 3]);
        let (c2, d) = desembala(&v).unwrap();
        assert_eq!(c2, c);
        assert_eq!(d, &[1, 2, 3]);
    }
}
