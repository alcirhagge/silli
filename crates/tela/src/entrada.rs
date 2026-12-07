//! Canal de mouse/teclado: escritório → casa, confiável e em ordem.
//!
//! Cada evento ganha um número de sequência. Quem envia repete tudo que ainda não foi confirmado
//! (a cada pacote novo e, sem novidade, a cada 25 ms). Quem recebe aplica só o próximo da fila
//! (nunca pula, nunca repete) e confirma o último aplicado. Clique perdido não existe.
//!
//! Pacote ENTRADA: "SI" versão 5 · seq do 1º evento (u32) · quantidade (u8) · eventos de 8 bytes.
//! Pacote ACK:     "SI" versão 6 · último seq aplicado (u32).

use silli_transporte::pacote::{tipo, ACK_ENTRADA, ENTRADA, MAGIA, VERSAO};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
    /// Posição absoluta em pixels da imagem de origem.
    Move { x: u16, y: u16 },
    /// Movimento relativo do mouse, usado com o cursor capturado em jogos.
    MoveRel { dx: i16, dy: i16 },
    /// 0 = esquerdo, 1 = direito, 2 = meio.
    Botao { botao: u8, desce: bool },
    /// Em unidades do Windows (120 = 1 "dente" da roda).
    Roda { dy: i16, dx: i16 },
    /// Código de varredura físico (independe do layout) + se é tecla estendida.
    Tecla {
        scan: u16,
        estendida: bool,
        desce: bool,
    },
    /// Unidade UTF-16 enviada por métodos de entrada Unicode do Windows (VK_PACKET).
    Texto { utf16: u16, desce: bool },
    /// Comando pro PC acessado (ver `CMD_*`).
    Controle { cmd: u8, arg: u16 },
    /// Estado inteiro do controle de Xbox do modo gamer (ver `controle.rs`): botões do XInput,
    /// gatilhos em 0–15 (esquerdo no nibble baixo) e eixos em ±127 (y para cima positivo).
    Manete {
        botoes: u16,
        gatilhos: u8,
        eixos: [i8; 4],
    },
}

/// Trocar o monitor capturado (arg = índice).
pub const CMD_MONITOR: u8 = 1;
/// Quem vê encerrou a sessão.
pub const CMD_DESCONECTAR: u8 = 2;
/// Áudio: bit 0 = transmitir; bit 1 = silenciar temporariamente a saída do PC acessado.
pub const CMD_AUDIO: u8 = 3;
/// Sequência de segurança do Windows, via serviço e respeitando a política local.
pub const CMD_CTRL_ALT_DEL: u8 = 4;
/// Solicita o estado da entrega de mouse e teclado ao anfitrião.
pub const CMD_DIAGNOSTICO_ENTRADA: u8 = 5;
/// Qualidade da imagem (arg = posição em `qualidade::NIVEIS`). O PC confirma por mensagem.
pub const CMD_QUALIDADE: u8 = 6;
/// Modo gamer: arg 1 pluga um controle de Xbox no PC, 0 tira. O PC responde com `controle.rs`.
pub const CMD_CONTROLE: u8 = 7;

/// Lugar de um evento que esta versão não conhece: é ignorado, mas mantém a numeração (sem ele,
/// o evento seguinte do pacote seria aplicado com o número errado).
const IGNORADO: Ev = Ev::Controle { cmd: 0, arg: 0 };

const LIMITE_PENDENTES: usize = 4096;
const RESERVA_CONTROLES: usize = 128;

const MAX_POR_PACOTE: usize = 120;

impl Ev {
    fn bytes(&self) -> [u8; 8] {
        let mut b = [0u8; 8];
        match *self {
            Ev::Move { x, y } => {
                b[0] = 1;
                b[2..4].copy_from_slice(&x.to_le_bytes());
                b[4..6].copy_from_slice(&y.to_le_bytes());
            }
            Ev::MoveRel { dx, dy } => {
                b[0] = 7;
                b[2..4].copy_from_slice(&dx.to_le_bytes());
                b[4..6].copy_from_slice(&dy.to_le_bytes());
            }
            Ev::Botao { botao, desce } => {
                b[0] = 2;
                b[1] = desce as u8;
                b[2] = botao;
            }
            Ev::Roda { dy, dx } => {
                b[0] = 3;
                b[2..4].copy_from_slice(&dy.to_le_bytes());
                b[4..6].copy_from_slice(&dx.to_le_bytes());
            }
            Ev::Tecla {
                scan,
                estendida,
                desce,
            } => {
                b[0] = 4;
                b[1] = desce as u8 | (estendida as u8) << 1;
                b[2..4].copy_from_slice(&scan.to_le_bytes());
            }
            Ev::Controle { cmd, arg } => {
                b[0] = 5;
                b[1] = cmd;
                b[2..4].copy_from_slice(&arg.to_le_bytes());
            }
            Ev::Texto { utf16, desce } => {
                b[0] = 6;
                b[1] = desce as u8;
                b[2..4].copy_from_slice(&utf16.to_le_bytes());
            }
            Ev::Manete {
                botoes,
                gatilhos,
                eixos,
            } => {
                b[0] = 8;
                b[1..3].copy_from_slice(&botoes.to_le_bytes());
                for (i, e) in eixos.iter().enumerate() {
                    b[3 + i] = *e as u8;
                }
                b[7] = gatilhos;
            }
        }
        b
    }

    fn de(b: &[u8]) -> Option<Self> {
        let u = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        Some(match b[0] {
            1 => Ev::Move { x: u(2), y: u(4) },
            7 => Ev::MoveRel {
                dx: u(2) as i16,
                dy: u(4) as i16,
            },
            2 => Ev::Botao {
                botao: b[2],
                desce: b[1] & 1 != 0,
            },
            3 => Ev::Roda {
                dy: u(2) as i16,
                dx: u(4) as i16,
            },
            4 => Ev::Tecla {
                scan: u(2),
                estendida: b[1] & 2 != 0,
                desce: b[1] & 1 != 0,
            },
            5 => Ev::Controle {
                cmd: b[1],
                arg: u(2),
            },
            6 => Ev::Texto {
                utf16: u(2),
                desce: b[1] & 1 != 0,
            },
            8 => Ev::Manete {
                botoes: u(1),
                gatilhos: b[7],
                eixos: [b[3] as i8, b[4] as i8, b[5] as i8, b[6] as i8],
            },
            _ => return None,
        })
    }
}

fn cabecalho(t: u8) -> Vec<u8> {
    vec![MAGIA[0], MAGIA[1], VERSAO, t]
}

pub fn pacote_entrada(seq_primeiro: u32, evs: &[Ev]) -> Vec<u8> {
    let mut v = cabecalho(ENTRADA);
    v.extend_from_slice(&seq_primeiro.to_le_bytes());
    v.push(evs.len() as u8);
    for e in evs {
        v.extend_from_slice(&e.bytes());
    }
    v
}

pub fn le_entrada(b: &[u8]) -> Option<(u32, Vec<Ev>)> {
    if tipo(b)? != ENTRADA || b.len() < 9 {
        return None;
    }
    let seq = u32::from_le_bytes(b[4..8].try_into().ok()?);
    let n = b[8] as usize;
    if b.len() < 9 + n * 8 {
        return None;
    }
    let evs = (0..n)
        .map(|i| Ev::de(&b[9 + i * 8..9 + i * 8 + 8]).unwrap_or(IGNORADO))
        .collect();
    Some((seq, evs))
}

pub fn pacote_ack(seq: u32) -> Vec<u8> {
    let mut v = cabecalho(ACK_ENTRADA);
    v.extend_from_slice(&seq.to_le_bytes());
    v
}

pub fn le_ack(b: &[u8]) -> Option<u32> {
    (tipo(b)? == ACK_ENTRADA && b.len() >= 8)
        .then(|| u32::from_le_bytes(b[4..8].try_into().unwrap()))
}

/// Lado que envia (escritório).
pub struct CanalEnvio {
    proximo: u32,
    pendentes: VecDeque<(u32, Ev)>,
    tem_novo: bool,
    ultimo_envio_us: u64,
    saturado: bool,
}

impl Default for CanalEnvio {
    fn default() -> Self {
        Self {
            proximo: 1,
            pendentes: VecDeque::new(),
            tem_novo: false,
            ultimo_envio_us: 0,
            saturado: false,
        }
    }
}

impl CanalEnvio {
    pub fn empurra(&mut self, ev: Ev) {
        // O controle também: o celular repete o estado a cada 250 ms.
        let movimento = matches!(ev, Ev::Move { .. } | Ev::MoveRel { .. } | Ev::Manete { .. });
        if movimento && self.pendentes.len() >= LIMITE_PENDENTES - RESERVA_CONTROLES {
            return;
        }
        if self.pendentes.len() >= LIMITE_PENDENTES {
            self.saturado = true;
            return;
        }
        self.pendentes.push_back((self.proximo, ev));
        self.proximo = self.proximo.wrapping_add(1);
        self.tem_novo = true;
    }

    pub fn saturou(&self) -> bool {
        self.saturado
    }

    /// Pacote a enviar agora, se houver: sempre que chegou evento novo, ou repetição a cada 25 ms.
    pub fn pacote(&mut self, agora_us: u64) -> Option<Vec<u8>> {
        if self.pendentes.is_empty() {
            return None;
        }
        if !self.tem_novo && agora_us.saturating_sub(self.ultimo_envio_us) < 25_000 {
            return None;
        }
        self.tem_novo = false;
        self.ultimo_envio_us = agora_us;
        let seq0 = self.pendentes[0].0;
        let evs: Vec<Ev> = self
            .pendentes
            .iter()
            .take(MAX_POR_PACOTE)
            .map(|(_, e)| *e)
            .collect();
        Some(pacote_entrada(seq0, &evs))
    }

    pub fn confirma(&mut self, seq: u32) {
        while matches!(self.pendentes.front(), Some((s, _)) if (seq.wrapping_sub(*s) as i32) >= 0) {
            self.pendentes.pop_front();
        }
    }

    #[cfg(test)]
    pub fn pendentes(&self) -> usize {
        self.pendentes.len()
    }
}

/// Lado que recebe (casa).
#[derive(Default)]
pub struct CanalRecebe {
    aplicado: Option<u32>,
}

impl CanalRecebe {
    /// Devolve os eventos novos, em ordem, e o seq a confirmar.
    pub fn recebe(&mut self, seq_primeiro: u32, evs: &[Ev]) -> (Vec<Ev>, u32) {
        let mut ultimo = *self.aplicado.get_or_insert(seq_primeiro.wrapping_sub(1));
        let mut novos = Vec::new();
        for (i, e) in evs.iter().enumerate() {
            let s = seq_primeiro.wrapping_add(i as u32);
            if s == ultimo.wrapping_add(1) {
                novos.push(*e);
                ultimo = s;
            }
        }
        self.aplicado = Some(ultimo);
        (novos, ultimo)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn excesso_de_movimentos_preserva_sequencia_e_clique() {
        let mut tx = CanalEnvio::default();
        let mut rx = CanalRecebe::default();
        tx.empurra(Ev::Move { x: 1, y: 1 });
        let (seq, evs) = le_entrada(&tx.pacote(0).unwrap()).unwrap();
        let (_, ack) = rx.recebe(seq, &evs);
        tx.confirma(ack);

        for _ in 0..LIMITE_PENDENTES * 2 {
            tx.empurra(Ev::Move { x: 2, y: 2 });
        }
        let clique = Ev::Botao {
            botao: 0,
            desce: false,
        };
        tx.empurra(clique);
        assert!(!tx.saturou());
        let mut recebido = Vec::new();
        let mut tempo = 25_000;
        while let Some(pacote) = tx.pacote(tempo) {
            let (seq, evs) = le_entrada(&pacote).unwrap();
            let (novos, ack) = rx.recebe(seq, &evs);
            assert!(!novos.is_empty());
            recebido.extend(novos);
            tx.confirma(ack);
            tempo += 25_000;
        }
        assert_eq!(recebido.len(), LIMITE_PENDENTES - RESERVA_CONTROLES + 1);
        assert_eq!(recebido.last(), Some(&clique));
    }

    #[test]
    fn evento_desconhecido_guarda_o_lugar() {
        // Um PC desta versão recebendo um tipo de evento do futuro (99) no meio do pacote.
        let mut p = pacote_entrada(
            10,
            &[
                Ev::Tecla {
                    scan: 0x1E,
                    estendida: false,
                    desce: true,
                },
                Ev::Roda { dy: 0, dx: 0 },
                Ev::Tecla {
                    scan: 0x1E,
                    estendida: false,
                    desce: false,
                },
            ],
        );
        p[9 + 8] = 99;
        let (seq, evs) = le_entrada(&p).unwrap();
        assert_eq!(evs.len(), 3);
        let mut rx = CanalRecebe::default();
        let (novos, ack) = rx.recebe(seq, &evs);
        assert_eq!(ack, 12, "a tecla solta é o 12º, não o 11º");
        assert_eq!(novos[1], IGNORADO);
        // Repetido (sem confirmação a tempo): nada é aplicado duas vezes.
        assert!(rx.recebe(seq, &evs).0.is_empty());
    }

    #[test]
    fn eventos_ida_e_volta() {
        let evs = vec![
            Ev::Manete {
                botoes: 0xF3FF,
                gatilhos: 0xF0,
                eixos: [127, -127, 0, -1],
            },
            Ev::Move { x: 1919, y: 1079 },
            Ev::Botao {
                botao: 1,
                desce: true,
            },
            Ev::Roda { dy: -240, dx: 120 },
            Ev::Tecla {
                scan: 0x1D,
                estendida: true,
                desce: false,
            },
            Ev::Texto {
                utf16: 0x00E7,
                desce: true,
            },
            Ev::Texto {
                utf16: 0x00E7,
                desce: false,
            },
            Ev::Texto {
                utf16: 0xD83D,
                desce: true,
            },
            Ev::Texto {
                utf16: 0xDE00,
                desce: true,
            },
            Ev::Controle {
                cmd: CMD_MONITOR,
                arg: 1,
            },
        ];
        let p = pacote_entrada(77, &evs);
        assert_eq!(le_entrada(&p), Some((77, evs)));
        assert_eq!(le_ack(&pacote_ack(99)), Some(99));
    }

    #[test]
    fn confiavel_com_perda_e_repeticao() {
        let mut tx = CanalEnvio::default();
        let mut rx = CanalRecebe::default();
        tx.empurra(Ev::Botao {
            botao: 0,
            desce: true,
        });
        tx.empurra(Ev::Botao {
            botao: 0,
            desce: false,
        });
        let _perdido = tx.pacote(0).unwrap(); // esse pacote some na rede
                                              // nada novo: só repete depois de 25 ms
        assert!(tx.pacote(10_000).is_none());
        tx.empurra(Ev::Tecla {
            scan: 0x1E,
            estendida: false,
            desce: true,
        });
        let p = tx.pacote(12_000).unwrap(); // leva os 3 (os 2 perdidos + o novo)
        let (s, evs) = le_entrada(&p).unwrap();
        let (novos, ack) = rx.recebe(s, &evs);
        assert_eq!(novos.len(), 3);
        // o mesmo pacote chegando duplicado não aplica de novo
        let (dup, _) = rx.recebe(s, &evs);
        assert!(dup.is_empty());
        tx.confirma(ack);
        assert_eq!(tx.pendentes(), 0);
        assert!(tx.pacote(100_000).is_none());
    }
}
