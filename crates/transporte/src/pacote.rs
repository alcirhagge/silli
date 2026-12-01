//! Formato dos pacotes (little-endian). Todo pacote começa com "SI" + versão + tipo.

pub const MAGIA: [u8; 2] = *b"SI";
pub const VERSAO: u8 = 1;

pub const DADO: u8 = 1;
pub const RETORNO: u8 = 2;
pub const OLA: u8 = 3;
pub const OLA_RESP: u8 = 4;
/// Reservados pro canal de entrada (mouse/teclado), que anda no sentido contrário do vídeo.
/// O transporte não interpreta: só entrega pra quem usa.
pub const ENTRADA: u8 = 5;
pub const ACK_ENTRADA: u8 = 6;
/// Autenticação: o PC acessado manda um desafio aleatório; quem vê responde com a prova (HMAC da senha).
pub const DESAFIO: u8 = 7;
pub const PROVA: u8 = 8;

/// Sonda sem sessão ou autenticação: só abre o filtro UDP do NAT para um candidato.
pub const SONDA_NAT: &[u8] = b"SILLI-NAT1";

/// Cabeçalho de DADO: 40 bytes.
pub const CAB_DADO: usize = 40;
/// Tamanho de cada pedaço do quadro. 1152 = 18 × 64 (par, como o Reed-Solomon exige).
/// Pacote final = 1192 bytes: cabe em qualquer MTU 1500 com folga pra túnel/PPPoE.
pub const PEDACO: usize = 1152;

pub fn tipo(buf: &[u8]) -> Option<u8> {
    (buf.len() >= 4 && buf[0..2] == MAGIA && buf[2] == VERSAO).then(|| buf[3])
}

fn u16_(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// Um pedaço de um quadro.
///   4..8 quadro · 8..10 índice · 10..12 k (originais) · 12..14 m (reparo)
///   16..20 tamanho do quadro · 20..24 seq do pacote · 24..32 ts do quadro · 32..40 ts do pacote
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CabDado {
    pub quadro: u32,
    pub indice: u16,
    pub k: u16,
    pub m: u16,
    pub tam_quadro: u32,
    pub seq: u32,
    pub ts_quadro: u64,
    pub ts_pacote: u64,
}

impl CabDado {
    pub fn escreve(&self, b: &mut [u8]) {
        b[0..2].copy_from_slice(&MAGIA);
        b[2] = VERSAO;
        b[3] = DADO;
        b[4..8].copy_from_slice(&self.quadro.to_le_bytes());
        b[8..10].copy_from_slice(&self.indice.to_le_bytes());
        b[10..12].copy_from_slice(&self.k.to_le_bytes());
        b[12..14].copy_from_slice(&self.m.to_le_bytes());
        b[14..16].copy_from_slice(&0u16.to_le_bytes());
        b[16..20].copy_from_slice(&self.tam_quadro.to_le_bytes());
        b[20..24].copy_from_slice(&self.seq.to_le_bytes());
        b[24..32].copy_from_slice(&self.ts_quadro.to_le_bytes());
        b[32..40].copy_from_slice(&self.ts_pacote.to_le_bytes());
    }

    /// Só reescreve seq e ts do pacote (feito na hora exata de enviar).
    pub fn carimba(b: &mut [u8], seq: u32, ts_pacote: u64) {
        b[20..24].copy_from_slice(&seq.to_le_bytes());
        b[32..40].copy_from_slice(&ts_pacote.to_le_bytes());
    }

    pub fn le(b: &[u8]) -> Option<Self> {
        if b.len() < CAB_DADO || tipo(b)? != DADO {
            return None;
        }
        Some(Self {
            quadro: u32_(b, 4),
            indice: u16_(b, 8),
            k: u16_(b, 10),
            m: u16_(b, 12),
            tam_quadro: u32_(b, 16),
            seq: u32_(b, 20),
            ts_quadro: u64_(b, 24),
            ts_pacote: u64_(b, 32),
        })
    }
}

/// Retorno do receptor pro emissor, a cada ~50 ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Retorno {
    /// Pacotes esperados (pela sequência) e recebidos no intervalo.
    pub esperados: u32,
    pub recebidos: u32,
    pub bytes: u32,
    pub intervalo_us: u32,
    /// Fila atual na rede: atraso médio do intervalo acima do mínimo visto (µs).
    pub fila_us: u32,
    /// Eco do último ts_pacote recebido e quanto tempo o receptor segurou antes de responder (pra RTT).
    pub eco_ts: u64,
    pub segurou_us: u32,
    /// Acumulados da sessão.
    pub quadros_ok: u32,
    pub recuperados: u32,
    pub perdidos: u32,
}

pub const TAM_RETORNO: usize = 4 + 4 * 6 + 8 + 4 * 4;

impl Retorno {
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(TAM_RETORNO);
        v.extend_from_slice(&MAGIA);
        v.push(VERSAO);
        v.push(RETORNO);
        for x in [
            self.esperados,
            self.recebidos,
            self.bytes,
            self.intervalo_us,
            self.fila_us,
        ] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&self.eco_ts.to_le_bytes());
        for x in [
            self.segurou_us,
            self.quadros_ok,
            self.recuperados,
            self.perdidos,
        ] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    pub fn le(b: &[u8]) -> Option<Self> {
        if b.len() < TAM_RETORNO || tipo(b)? != RETORNO {
            return None;
        }
        Some(Self {
            esperados: u32_(b, 4),
            recebidos: u32_(b, 8),
            bytes: u32_(b, 12),
            intervalo_us: u32_(b, 16),
            fila_us: u32_(b, 20),
            eco_ts: u64_(b, 28),
            segurou_us: u32_(b, 36),
            quadros_ok: u32_(b, 40),
            recuperados: u32_(b, 44),
            perdidos: u32_(b, 48),
        })
    }

    pub fn perda(&self) -> f64 {
        if self.esperados == 0 {
            0.0
        } else {
            (1.0 - self.recebidos as f64 / self.esperados as f64).clamp(0.0, 1.0)
        }
    }
}

/// OLA / OLA_RESP: abre a sessão (e o buraco do NAT). Carga = id da sessão.
pub fn ola(tipo: u8, sessao: u32) -> Vec<u8> {
    let mut v = vec![MAGIA[0], MAGIA[1], VERSAO, tipo];
    v.extend_from_slice(&sessao.to_le_bytes());
    v
}

pub fn le_ola(b: &[u8]) -> Option<(u8, u32)> {
    let t = tipo(b)?;
    if (t == OLA || t == OLA_RESP) && b.len() >= 8 {
        Some((t, u32_(b, 4)))
    } else {
        None
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cabecalho_ida_e_volta() {
        let c = CabDado {
            quadro: 7,
            indice: 3,
            k: 10,
            m: 2,
            tam_quadro: 11000,
            seq: 99,
            ts_quadro: 123,
            ts_pacote: 456,
        };
        let mut b = vec![0u8; CAB_DADO + PEDACO];
        c.escreve(&mut b);
        assert_eq!(CabDado::le(&b), Some(c));
        CabDado::carimba(&mut b, 100, 789);
        let c2 = CabDado::le(&b).unwrap();
        assert_eq!((c2.seq, c2.ts_pacote, c2.quadro), (100, 789, 7));
    }

    #[test]
    fn retorno_ida_e_volta() {
        let r = Retorno {
            esperados: 100,
            recebidos: 97,
            bytes: 5,
            intervalo_us: 50_000,
            fila_us: 1234,
            eco_ts: 9,
            segurou_us: 8,
            quadros_ok: 1,
            recuperados: 2,
            perdidos: 3,
        };
        let b = r.bytes();
        assert_eq!(b.len(), TAM_RETORNO);
        assert_eq!(Retorno::le(&b), Some(r));
        assert!((r.perda() - 0.03).abs() < 1e-9);
    }
}
