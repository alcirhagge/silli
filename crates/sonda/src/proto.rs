//! Formato dos pacotes da sonda (tudo little-endian).
//!
//! Cabeçalho fixo de 20 bytes:
//!   0..2   magia "SL"
//!   2      versão
//!   3      tipo
//!   4..8   sessão (u32)
//!   8..12  sequência (u32)
//!   12..20 carimbo de envio em µs no relógio de quem enviou (u64)
//! O resto é carga, que depende do tipo.

pub const MAGIA: [u8; 2] = *b"SL";
pub const VERSAO: u8 = 1;
pub const CAB: usize = 20;

pub const OLA: u8 = 1;
pub const OLA_RESP: u8 = 2;
pub const PING: u8 = 3;
pub const PONG: u8 = 4;
pub const DADO: u8 = 5;
pub const PEDE_RELATORIO: u8 = 6;
pub const RELATORIO: u8 = 7;
pub const PEDE_DESCIDA: u8 = 8;
pub const DESCIDA: u8 = 9;
pub const FIM_DESCIDA: u8 = 10;

#[derive(Clone, Copy, Debug)]
pub struct Cab {
    pub tipo: u8,
    pub sessao: u32,
    pub seq: u32,
    pub ts: u64,
}

pub fn escreve(buf: &mut [u8], c: Cab) {
    buf[0..2].copy_from_slice(&MAGIA);
    buf[2] = VERSAO;
    buf[3] = c.tipo;
    buf[4..8].copy_from_slice(&c.sessao.to_le_bytes());
    buf[8..12].copy_from_slice(&c.seq.to_le_bytes());
    buf[12..20].copy_from_slice(&c.ts.to_le_bytes());
}

pub fn le(buf: &[u8]) -> Option<Cab> {
    if buf.len() < CAB || buf[0..2] != MAGIA || buf[2] != VERSAO {
        return None;
    }
    Some(Cab {
        tipo: buf[3],
        sessao: u32::from_le_bytes(buf[4..8].try_into().ok()?),
        seq: u32::from_le_bytes(buf[8..12].try_into().ok()?),
        ts: u64::from_le_bytes(buf[12..20].try_into().ok()?),
    })
}

/// Monta um pacote só com cabeçalho + carga.
pub fn pacote(c: Cab, carga: &[u8]) -> Vec<u8> {
    let mut v = vec![0u8; CAB + carga.len()];
    escreve(&mut v, c);
    v[CAB..].copy_from_slice(carga);
    v
}

/// Parâmetros de um pedido de descida (escuta -> liga).
pub struct PedidoDescida {
    pub kbps: u32,
    pub ms: u32,
    pub tamanho: u16,
}

impl PedidoDescida {
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(10);
        v.extend_from_slice(&self.kbps.to_le_bytes());
        v.extend_from_slice(&self.ms.to_le_bytes());
        v.extend_from_slice(&self.tamanho.to_le_bytes());
        v
    }
    pub fn de(b: &[u8]) -> Option<Self> {
        if b.len() < 10 {
            return None;
        }
        Some(Self {
            kbps: u32::from_le_bytes(b[0..4].try_into().ok()?),
            ms: u32::from_le_bytes(b[4..8].try_into().ok()?),
            tamanho: u16::from_le_bytes(b[8..10].try_into().ok()?),
        })
    }
}
