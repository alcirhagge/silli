//! Protocolo do ponto de encontro (UDP, little-endian). Todo pacote começa com "SP" + versão + tipo.
//!
//! O ponto de encontro APRESENTA os dois lados. Se o caminho direto não abrir, ele também repassa os
//! pacotes (`retransmissor`), já cifrados de ponta a ponta: vídeo, mouse, teclado e senha ele não lê.
//!
//!   PC acessado → REGISTRA(código, dono, chave pública, endereços locais)   a cada 5 s
//!   ponto       → REGISTRADO(situação, endereço público visto)
//!   quem vê     → PROCURA(código, pedido, endereços locais)
//!   ponto       → ENCONTRADO(pedido, situação, chave pública, candidatos do PC acessado)   pra quem vê
//!
//! A chave pública (Ed25519) deixa quem vê conferir que está falando com o PC certo: o PC acessado
//! assina o aperto de mão, e ninguém no meio do caminho consegue imitar.
//!   ponto       → CHAMADA(código, pedido, candidatos de quem vê)            pro PC acessado
//!   ponto       → SITUACAO(pedido, PC_CALADO)   pra quem vê, se o PC não respondeu à chamada
//!                 (versões antigas ignoram: tipo desconhecido)
//!
//! Candidatos = endereços locais (rede interna, tentados primeiro) + o endereço público que o ponto viu
//! + o próprio ponto (caminho reserva).

pub mod retransmissor;
pub mod servidor;

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

pub const MAGIA: [u8; 2] = *b"SP";
pub const VERSAO: u8 = 2;
pub const PORTA_PADRAO: u16 = 47900;
pub const PORTA_LAN: u16 = 47801;

pub const REGISTRA: u8 = 1;
pub const REGISTRADO: u8 = 2;
pub const PROCURA: u8 = 3;
pub const ENCONTRADO: u8 = 4;
pub const CHAMADA: u8 = 5;
const PROCURA_LAN: u8 = 6;
const ENCONTRADO_LAN: u8 = 7;
const CHAMADA_LAN: u8 = 8;
pub const SITUACAO: u8 = 9;

pub const OK: u8 = 0;
/// REGISTRADO: o código já pertence a outro PC (outro "dono").
pub const EM_USO: u8 = 1;
/// ENCONTRADO: não há PC ligado com esse código.
pub const NAO_ENCONTRADO: u8 = 2;
/// ENCONTRADO: procurou demais em pouco tempo (proteção contra adivinhar códigos).
pub const LIMITE: u8 = 3;
/// SITUACAO: o PC foi achado, mas não respondeu à chamada (nenhum OLA chegou pelo ponto).
pub const PC_CALADO: u8 = 4;

const MAX_CANDIDATOS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Registra {
        codigo: u32,
        dono: [u8; 16],
        chave: [u8; 32],
        locais: Vec<SocketAddrV4>,
    },
    Registrado {
        situacao: u8,
        publico: SocketAddrV4,
    },
    Procura {
        codigo: u32,
        pedido: u32,
        locais: Vec<SocketAddrV4>,
    },
    Encontrado {
        pedido: u32,
        situacao: u8,
        chave: [u8; 32],
        candidatos: Vec<SocketAddrV4>,
    },
    Chamada {
        codigo: u32,
        pedido: u32,
        candidatos: Vec<SocketAddrV4>,
    },
    /// Notícia do ponto sobre um pedido em andamento (ex.: `PC_CALADO`).
    Situacao {
        pedido: u32,
        situacao: u8,
    },
    ProcuraLan {
        codigo: u32,
        pedido: u32,
    },
    EncontradoLan {
        codigo: u32,
        pedido: u32,
        chave: [u8; 32],
    },
    ChamadaLan {
        codigo: u32,
        pedido: u32,
    },
}

fn poe_end(v: &mut Vec<u8>, a: &SocketAddrV4) {
    v.extend_from_slice(&a.ip().octets());
    v.extend_from_slice(&a.port().to_le_bytes());
}

fn poe_lista(v: &mut Vec<u8>, l: &[SocketAddrV4]) {
    let n = l.len().min(MAX_CANDIDATOS);
    v.push(n as u8);
    for a in &l[..n] {
        poe_end(v, a);
    }
}

struct Leitor<'a>(&'a [u8]);

impl Leitor<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }
    fn end(&mut self) -> Option<SocketAddrV4> {
        let b = self.bytes(6)?;
        Some(SocketAddrV4::new(
            Ipv4Addr::new(b[0], b[1], b[2], b[3]),
            u16::from_le_bytes([b[4], b[5]]),
        ))
    }
    fn lista(&mut self) -> Option<Vec<SocketAddrV4>> {
        let n = (self.u8()? as usize).min(MAX_CANDIDATOS);
        (0..n).map(|_| self.end()).collect()
    }
}

impl Msg {
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = vec![MAGIA[0], MAGIA[1], VERSAO, 0];
        match self {
            Msg::Registra {
                codigo,
                dono,
                chave,
                locais,
            } => {
                v[3] = REGISTRA;
                v.extend_from_slice(&codigo.to_le_bytes());
                v.extend_from_slice(dono);
                v.extend_from_slice(chave);
                poe_lista(&mut v, locais);
            }
            Msg::Registrado { situacao, publico } => {
                v[3] = REGISTRADO;
                v.push(*situacao);
                poe_end(&mut v, publico);
            }
            Msg::Procura {
                codigo,
                pedido,
                locais,
            } => {
                v[3] = PROCURA;
                v.extend_from_slice(&codigo.to_le_bytes());
                v.extend_from_slice(&pedido.to_le_bytes());
                poe_lista(&mut v, locais);
            }
            Msg::Encontrado {
                pedido,
                situacao,
                chave,
                candidatos,
            } => {
                v[3] = ENCONTRADO;
                v.extend_from_slice(&pedido.to_le_bytes());
                v.push(*situacao);
                v.extend_from_slice(chave);
                poe_lista(&mut v, candidatos);
            }
            Msg::Chamada {
                codigo,
                pedido,
                candidatos,
            } => {
                v[3] = CHAMADA;
                v.extend_from_slice(&codigo.to_le_bytes());
                v.extend_from_slice(&pedido.to_le_bytes());
                poe_lista(&mut v, candidatos);
            }
            Msg::ProcuraLan { codigo, pedido } | Msg::ChamadaLan { codigo, pedido } => {
                v[3] = if matches!(self, Msg::ProcuraLan { .. }) {
                    PROCURA_LAN
                } else {
                    CHAMADA_LAN
                };
                v.extend_from_slice(&codigo.to_le_bytes());
                v.extend_from_slice(&pedido.to_le_bytes());
            }
            Msg::Situacao { pedido, situacao } => {
                v[3] = SITUACAO;
                v.extend_from_slice(&pedido.to_le_bytes());
                v.push(*situacao);
            }
            Msg::EncontradoLan {
                codigo,
                pedido,
                chave,
            } => {
                v[3] = ENCONTRADO_LAN;
                v.extend_from_slice(&codigo.to_le_bytes());
                v.extend_from_slice(&pedido.to_le_bytes());
                v.extend_from_slice(chave);
            }
        }
        v
    }

    pub fn le(b: &[u8]) -> Option<Self> {
        if b.len() < 4 || b[0..2] != MAGIA || b[2] != VERSAO {
            return None;
        }
        let mut l = Leitor(&b[4..]);
        Some(match b[3] {
            REGISTRA => Msg::Registra {
                codigo: l.u32()?,
                dono: l.bytes(16)?.try_into().ok()?,
                chave: l.bytes(32)?.try_into().ok()?,
                locais: l.lista()?,
            },
            REGISTRADO => Msg::Registrado {
                situacao: l.u8()?,
                publico: l.end()?,
            },
            PROCURA => Msg::Procura {
                codigo: l.u32()?,
                pedido: l.u32()?,
                locais: l.lista()?,
            },
            ENCONTRADO => Msg::Encontrado {
                pedido: l.u32()?,
                situacao: l.u8()?,
                chave: l.bytes(32)?.try_into().ok()?,
                candidatos: l.lista()?,
            },
            CHAMADA => Msg::Chamada {
                codigo: l.u32()?,
                pedido: l.u32()?,
                candidatos: l.lista()?,
            },
            PROCURA_LAN if b.len() == 12 => Msg::ProcuraLan {
                codigo: l.u32()?,
                pedido: l.u32()?,
            },
            CHAMADA_LAN if b.len() == 12 => Msg::ChamadaLan {
                codigo: l.u32()?,
                pedido: l.u32()?,
            },
            ENCONTRADO_LAN if b.len() == 44 => Msg::EncontradoLan {
                codigo: l.u32()?,
                pedido: l.u32()?,
                chave: l.bytes(32)?.try_into().ok()?,
            },
            SITUACAO if b.len() == 9 => Msg::Situacao {
                pedido: l.u32()?,
                situacao: l.u8()?,
            },
            _ => return None,
        })
    }
}

/// Só IPv4 por enquanto (a rede do ISP é toda IPv4).
pub fn v4(a: SocketAddr) -> Option<SocketAddrV4> {
    match a {
        SocketAddr::V4(a) => Some(a),
        SocketAddr::V6(a) => a
            .ip()
            .to_ipv4_mapped()
            .map(|ip| SocketAddrV4::new(ip, a.port())),
    }
}

/// É pacote do ponto de encontro? (pra separar do tráfego do transporte no mesmo socket)
pub fn eh_do_ponto(b: &[u8]) -> bool {
    b.len() >= 4 && b[0..2] == MAGIA
}

/// Código de 9 dígitos formatado pra gente ler: "123 456 789".
pub fn formata_codigo(c: u32) -> String {
    let s = format!("{c:09}");
    format!("{} {} {}", &s[0..3], &s[3..6], &s[6..9])
}

/// Aceita "123 456 789", "123456789", "123-456-789"…
pub fn le_codigo(s: &str) -> Option<u32> {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    (d.len() == 9).then(|| d.parse().ok()).flatten()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn a(s: &str) -> SocketAddrV4 {
        s.parse().unwrap()
    }

    #[test]
    fn mensagens_ida_e_volta() {
        let ms = vec![
            Msg::Registra {
                codigo: 123_456_789,
                dono: [7; 16],
                chave: [3; 32],
                locais: vec![a("100.109.0.168:47800"), a("192.168.0.5:5000")],
            },
            Msg::Registrado {
                situacao: EM_USO,
                publico: a("177.91.232.94:61000"),
            },
            Msg::Procura {
                codigo: 999_999_999,
                pedido: 42,
                locais: vec![],
            },
            Msg::Encontrado {
                pedido: 42,
                situacao: OK,
                chave: [5; 32],
                candidatos: vec![a("10.0.0.1:1")],
            },
            Msg::Situacao {
                pedido: 0xDEAD_BEEF,
                situacao: PC_CALADO,
            },
            Msg::Chamada {
                codigo: 1,
                pedido: 2,
                candidatos: vec![a("1.2.3.4:5")],
            },
        ];
        for m in ms {
            assert_eq!(Msg::le(&m.bytes()), Some(m));
        }
    }

    #[test]
    fn codigo_formatado() {
        assert_eq!(formata_codigo(12_345), "000 012 345");
        assert_eq!(le_codigo("123 456 789"), Some(123_456_789));
        assert_eq!(le_codigo("123-456-78"), None);
    }
}
