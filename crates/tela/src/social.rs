//! Pequenos dados de sessão que seguem o mesmo transporte UDP cifrado.

use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

pub const CHAT: u8 = 14;
pub const CHAT_ACK: u8 = 15;
pub const MAX_CHAT: usize = 512;
pub const MAX_HISTORICO: usize = 40;
pub const CLIPBOARD: u8 = 23;
pub const CLIPBOARD_ACK: u8 = 24;
pub const CLIPBOARD_CONFIG: u8 = 25;
pub const MAX_CLIPBOARD: usize = 16 * 1024;
pub const CLIPBOARD_PARTE: usize = 700;
const MAX_CLIPBOARD_PENDENTES: usize = 4;
const MAX_CLIPBOARD_CACHE: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinhaChat {
    pub local: bool,
    pub texto: String,
    pub quando: u64,
}

pub fn registra(historico: &mut VecDeque<LinhaChat>, local: bool, texto: String) {
    let quando = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    historico.push_back(LinhaChat {
        local,
        texto,
        quando,
    });
    while historico.len() > MAX_HISTORICO {
        historico.pop_front();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pacote {
    Chat {
        id: u32,
        texto: String,
    },
    ChatAck {
        id: u32,
    },
    ClipboardParte {
        id: u32,
        indice: u16,
        total: u16,
        bytes: u32,
        dados: Vec<u8>,
    },
    ClipboardAck {
        id: u32,
    },
    ClipboardConfiguracao {
        habilitada: bool,
    },
}

pub fn clipboard(id: u32, texto: &str) -> Option<Vec<Vec<u8>>> {
    let dados = texto.as_bytes();
    if dados.len() > MAX_CLIPBOARD || texto.contains('\0') {
        return None;
    }
    let total = dados.len().div_ceil(CLIPBOARD_PARTE).max(1);
    if total > u16::MAX as usize {
        return None;
    }
    Some(
        (0..total)
            .map(|i| {
                let ini = i * CLIPBOARD_PARTE;
                let fim = (ini + CLIPBOARD_PARTE).min(dados.len());
                let parte = &dados[ini..fim];
                let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, CLIPBOARD];
                p.extend_from_slice(&id.to_le_bytes());
                p.extend_from_slice(&(i as u16).to_le_bytes());
                p.extend_from_slice(&(total as u16).to_le_bytes());
                p.extend_from_slice(&(dados.len() as u32).to_le_bytes());
                p.extend_from_slice(&(parte.len() as u16).to_le_bytes());
                p.extend_from_slice(parte);
                p
            })
            .collect(),
    )
}

pub fn clipboard_ack(id: u32) -> Vec<u8> {
    let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, CLIPBOARD_ACK];
    p.extend_from_slice(&id.to_le_bytes());
    p
}

pub fn clipboard_configuracao(habilitada: bool) -> Vec<u8> {
    vec![
        MAGIA[0],
        MAGIA[1],
        VERSAO,
        CLIPBOARD_CONFIG,
        habilitada as u8,
    ]
}

pub fn chat(id: u32, texto: &str) -> Option<Vec<u8>> {
    let texto: String = texto.chars().filter(|c| !c.is_control()).collect();
    if texto.is_empty() || texto.len() > MAX_CHAT {
        return None;
    }
    let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, CHAT];
    p.extend_from_slice(&id.to_le_bytes());
    p.extend_from_slice(&(texto.len() as u16).to_le_bytes());
    p.extend_from_slice(texto.as_bytes());
    Some(p)
}

pub fn chat_ack(id: u32) -> Vec<u8> {
    let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, CHAT_ACK];
    p.extend_from_slice(&id.to_le_bytes());
    p
}

pub fn le(p: &[u8]) -> Option<Pacote> {
    match tipo(p)? {
        CHAT if p.len() >= 10 => {
            let id = u32::from_le_bytes(p[4..8].try_into().ok()?);
            let len = u16::from_le_bytes(p[8..10].try_into().ok()?) as usize;
            if len == 0 || len > MAX_CHAT || p.len() != 10 + len {
                return None;
            }
            let texto = std::str::from_utf8(&p[10..]).ok()?;
            if texto.chars().any(char::is_control) {
                return None;
            }
            Some(Pacote::Chat {
                id,
                texto: texto.to_owned(),
            })
        }
        CHAT_ACK if p.len() == 8 => Some(Pacote::ChatAck {
            id: u32::from_le_bytes(p[4..8].try_into().ok()?),
        }),
        CLIPBOARD if p.len() >= 18 => {
            let id = u32::from_le_bytes(p[4..8].try_into().ok()?);
            let indice = u16::from_le_bytes(p[8..10].try_into().ok()?);
            let total = u16::from_le_bytes(p[10..12].try_into().ok()?);
            let bytes = u32::from_le_bytes(p[12..16].try_into().ok()?) as usize;
            let n = u16::from_le_bytes(p[16..18].try_into().ok()?) as usize;
            if bytes > MAX_CLIPBOARD
                || total == 0
                || total as usize != bytes.div_ceil(CLIPBOARD_PARTE).max(1)
                || indice >= total
                || n != (bytes.saturating_sub(indice as usize * CLIPBOARD_PARTE))
                    .min(CLIPBOARD_PARTE)
                || p.len() != 18 + n
            {
                return None;
            }
            Some(Pacote::ClipboardParte {
                id,
                indice,
                total,
                bytes: bytes as u32,
                dados: p[18..].to_vec(),
            })
        }
        CLIPBOARD_ACK if p.len() == 8 => Some(Pacote::ClipboardAck {
            id: u32::from_le_bytes(p[4..8].try_into().ok()?),
        }),
        CLIPBOARD_CONFIG if p.len() == 5 && p[4] <= 1 => Some(Pacote::ClipboardConfiguracao {
            habilitada: p[4] == 1,
        }),
        _ => None,
    }
}

pub fn eh_extensao(p: &[u8]) -> bool {
    crate::transferencia::le(p).is_some()
        || crate::papel::le(p).is_some()
        || matches!(
            le(p),
            Some(
                Pacote::ClipboardParte { .. }
                    | Pacote::ClipboardAck { .. }
                    | Pacote::ClipboardConfiguracao { .. }
            )
        )
}

pub fn eh_clipboard(p: &[u8]) -> bool {
    matches!(
        le(p),
        Some(
            Pacote::ClipboardParte { .. }
                | Pacote::ClipboardAck { .. }
                | Pacote::ClipboardConfiguracao { .. }
        )
    )
}

struct MontagemClipboard {
    total_bytes: usize,
    total_partes: usize,
    partes: BTreeMap<u16, Vec<u8>>,
    atualizado: Instant,
}

#[derive(Default)]
pub struct ReceptorClipboard {
    pendentes: BTreeMap<u32, MontagemClipboard>,
    aguardando_confirmacao: BTreeMap<u32, String>,
    concluidos: VecDeque<u32>,
}

impl ReceptorClipboard {
    /// Reúne pedaços com limites fixos. Retorna o texto e ACK assim que a mensagem fica completa;
    /// mensagens concluídas são lembradas para repetir o ACK se ele se perder na rede.
    pub fn recebe(&mut self, p: &[u8]) -> Option<(u32, Option<String>)> {
        let Pacote::ClipboardParte {
            id,
            indice,
            total,
            bytes,
            dados,
        } = le(p)?
        else {
            return None;
        };
        if self.concluidos.contains(&id) {
            return Some((id, None));
        }
        if let Some(texto) = self.aguardando_confirmacao.get(&id) {
            return Some((id, Some(texto.clone())));
        }
        let total_bytes = bytes as usize;
        let total_partes = total as usize;
        self.pendentes
            .retain(|_, m| m.atualizado.elapsed() < Duration::from_secs(10));
        if !self.pendentes.contains_key(&id) {
            if self.pendentes.len() >= MAX_CLIPBOARD_PENDENTES {
                return None;
            }
            self.pendentes.insert(
                id,
                MontagemClipboard {
                    total_bytes,
                    total_partes,
                    partes: BTreeMap::new(),
                    atualizado: Instant::now(),
                },
            );
        }
        let m = self.pendentes.get_mut(&id)?;
        if m.total_bytes != total_bytes || m.total_partes != total_partes {
            self.pendentes.remove(&id);
            return None;
        }
        m.atualizado = Instant::now();
        m.partes.entry(indice).or_insert(dados);
        if m.partes.len() != m.total_partes {
            return None;
        }
        let mut texto = Vec::with_capacity(m.total_bytes);
        for i in 0..m.total_partes {
            texto.extend_from_slice(m.partes.get(&(i as u16))?);
        }
        if texto.len() != m.total_bytes {
            self.pendentes.remove(&id);
            return None;
        }
        let texto = String::from_utf8(texto).ok()?;
        if self.aguardando_confirmacao.len() >= MAX_CLIPBOARD_PENDENTES {
            return None;
        }
        self.pendentes.remove(&id);
        self.aguardando_confirmacao.insert(id, texto.clone());
        Some((id, Some(texto)))
    }

    pub fn confirma(&mut self, id: u32) -> Option<Vec<u8>> {
        self.aguardando_confirmacao.remove(&id)?;
        self.concluidos.push_back(id);
        while self.concluidos.len() > MAX_CLIPBOARD_CACHE {
            self.concluidos.pop_front();
        }
        Some(clipboard_ack(id))
    }

    pub fn ack_duplicado(&self, id: u32) -> Option<Vec<u8>> {
        self.concluidos.contains(&id).then(|| clipboard_ack(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_ida_volta_e_ack() {
        let pacote = chat(42, "Olá, escritório!").unwrap();
        assert_eq!(
            le(&pacote),
            Some(Pacote::Chat {
                id: 42,
                texto: "Olá, escritório!".into()
            })
        );
        assert_eq!(le(&chat_ack(42)), Some(Pacote::ChatAck { id: 42 }));
    }

    #[test]
    fn chat_rejeita_pacote_truncado_e_texto_grande() {
        let pacote = chat(1, "mensagem").unwrap();
        assert!(le(&pacote[..pacote.len() - 1]).is_none());
        assert!(chat(1, &"x".repeat(MAX_CHAT + 1)).is_none());
    }

    #[test]
    fn clipboard_fragmenta_reordena_e_confirma_duplicata() {
        let texto = "ê🚀a".repeat(900);
        let pacotes = clipboard(91, &texto).unwrap();
        assert!(pacotes.len() > 1);
        let mut rx = ReceptorClipboard::default();
        let mut pronto = None;
        for p in pacotes.iter().rev() {
            if let Some((id, Some(s))) = rx.recebe(p) {
                pronto = Some(s);
                assert_eq!(
                    le(&rx.confirma(id).unwrap()),
                    Some(Pacote::ClipboardAck { id: 91 })
                );
            }
        }
        assert_eq!(pronto.as_deref(), Some(texto.as_str()));
        assert_eq!(rx.recebe(&pacotes[0]), Some((91, None)));
        assert!(rx.ack_duplicado(91).is_some());
    }

    #[test]
    fn clipboard_rejeita_tamanho_invalido() {
        let mut p = clipboard(1, "abc").unwrap().remove(0);
        p[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(le(&p).is_none());
        assert!(clipboard(1, &"x".repeat(MAX_CLIPBOARD + 1)).is_none());
    }
}
