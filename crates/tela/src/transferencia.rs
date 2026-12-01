//! Protocolo pequeno para transferências autenticadas no canal UDP cifrado.
//! O chamador deve aceitar pacotes apenas depois do aperto de mão da sessão.

use sha2::{Digest, Sha256};
use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const OFERTA: u8 = 16;
pub const DECISAO: u8 = 17;
pub const BLOCO: u8 = 18;
pub const ACK: u8 = 19;
pub const FIM: u8 = 20;
pub const CONCLUIDO: u8 = 21;
pub const CANCELAR: u8 = 22;
pub const MAX_NOME: usize = 180;
pub const MAX_ARQUIVO: u64 = 2 * 1024 * 1024 * 1024;
pub const TAM_BLOCO: usize = 900;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pacote {
    Oferta {
        id: u32,
        tamanho: u64,
        nome: String,
    },
    Decisao {
        id: u32,
        aceitar: bool,
    },
    Bloco {
        id: u32,
        indice: u32,
        dados: Vec<u8>,
    },
    Ack {
        id: u32,
        indice: u32,
    },
    Fim {
        id: u32,
        sha256: [u8; 32],
    },
    Concluido {
        id: u32,
        sucesso: bool,
    },
    Cancelar {
        id: u32,
    },
}

fn prefixo(kind: u8, id: u32) -> Vec<u8> {
    let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, kind];
    p.extend_from_slice(&id.to_le_bytes());
    p
}

pub fn oferta(id: u32, tamanho: u64, nome: &str) -> Option<Vec<u8>> {
    let nome: String = nome.chars().filter(|c| !c.is_control()).collect();
    if tamanho == 0
        || tamanho > MAX_ARQUIVO
        || nome.is_empty()
        || nome.len() > MAX_NOME
        || nome.contains('/')
        || nome.contains('\\')
        || nome == "."
        || nome == ".."
    {
        return None;
    }
    let mut p = prefixo(OFERTA, id);
    p.extend_from_slice(&tamanho.to_le_bytes());
    p.extend_from_slice(&(nome.len() as u16).to_le_bytes());
    p.extend_from_slice(nome.as_bytes());
    Some(p)
}

pub fn decisao(id: u32, aceitar: bool) -> Vec<u8> {
    let mut p = prefixo(DECISAO, id);
    p.push(aceitar as u8);
    p
}

pub fn bloco(id: u32, indice: u32, dados: &[u8]) -> Option<Vec<u8>> {
    if dados.is_empty() || dados.len() > TAM_BLOCO {
        return None;
    }
    let mut p = prefixo(BLOCO, id);
    p.extend_from_slice(&indice.to_le_bytes());
    p.extend_from_slice(&(dados.len() as u16).to_le_bytes());
    p.extend_from_slice(dados);
    Some(p)
}

pub fn ack(id: u32, indice: u32) -> Vec<u8> {
    let mut p = prefixo(ACK, id);
    p.extend_from_slice(&indice.to_le_bytes());
    p
}

pub fn fim(id: u32, sha256: [u8; 32]) -> Vec<u8> {
    let mut p = prefixo(FIM, id);
    p.extend_from_slice(&sha256);
    p
}
pub fn concluido(id: u32, sucesso: bool) -> Vec<u8> {
    let mut p = prefixo(CONCLUIDO, id);
    p.push(sucesso as u8);
    p
}
pub fn cancelar(id: u32) -> Vec<u8> {
    prefixo(CANCELAR, id)
}

pub fn le(p: &[u8]) -> Option<Pacote> {
    let id = u32::from_le_bytes(p.get(4..8)?.try_into().ok()?);
    match tipo(p)? {
        OFERTA if p.len() >= 18 => {
            let tamanho = u64::from_le_bytes(p[8..16].try_into().ok()?);
            let n = u16::from_le_bytes(p[16..18].try_into().ok()?) as usize;
            if tamanho == 0 || tamanho > MAX_ARQUIVO || n == 0 || n > MAX_NOME || p.len() != 18 + n
            {
                return None;
            }
            let nome = std::str::from_utf8(&p[18..]).ok()?;
            if nome.chars().any(char::is_control)
                || nome.contains('/')
                || nome.contains('\\')
                || nome == "."
                || nome == ".."
            {
                return None;
            }
            Some(Pacote::Oferta {
                id,
                tamanho,
                nome: nome.to_owned(),
            })
        }
        DECISAO if p.len() == 9 && p[8] <= 1 => Some(Pacote::Decisao {
            id,
            aceitar: p[8] == 1,
        }),
        BLOCO if p.len() >= 15 => {
            let indice = u32::from_le_bytes(p[8..12].try_into().ok()?);
            let n = u16::from_le_bytes(p[12..14].try_into().ok()?) as usize;
            if n == 0 || n > TAM_BLOCO || p.len() != 14 + n {
                return None;
            }
            Some(Pacote::Bloco {
                id,
                indice,
                dados: p[14..].to_vec(),
            })
        }
        ACK if p.len() == 12 => Some(Pacote::Ack {
            id,
            indice: u32::from_le_bytes(p[8..12].try_into().ok()?),
        }),
        FIM if p.len() == 40 => Some(Pacote::Fim {
            id,
            sha256: p[8..40].try_into().ok()?,
        }),
        CONCLUIDO if p.len() == 9 && p[8] <= 1 => Some(Pacote::Concluido {
            id,
            sucesso: p[8] == 1,
        }),
        CANCELAR if p.len() == 8 => Some(Pacote::Cancelar { id }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacotes_de_transferencia_sao_validos_e_limitados() {
        assert_eq!(
            le(&oferta(4, 901, "relatorio.pdf").unwrap()),
            Some(Pacote::Oferta {
                id: 4,
                tamanho: 901,
                nome: "relatorio.pdf".into()
            })
        );
        let bloco = bloco(4, 1, &[0xA5; TAM_BLOCO]).unwrap();
        assert_eq!(
            le(&bloco),
            Some(Pacote::Bloco {
                id: 4,
                indice: 1,
                dados: vec![0xA5; TAM_BLOCO]
            })
        );
        assert_eq!(le(&ack(4, 1)), Some(Pacote::Ack { id: 4, indice: 1 }));
        assert_eq!(
            le(&decisao(4, true)),
            Some(Pacote::Decisao {
                id: 4,
                aceitar: true
            })
        );
        assert_eq!(
            le(&fim(4, [9; 32])),
            Some(Pacote::Fim {
                id: 4,
                sha256: [9; 32]
            })
        );
        assert_eq!(
            le(&concluido(4, true)),
            Some(Pacote::Concluido {
                id: 4,
                sucesso: true
            })
        );
        assert_eq!(le(&cancelar(4)), Some(Pacote::Cancelar { id: 4 }));
    }

    #[test]
    fn rejeita_caminhos_tamanhos_e_blocos_invalidos() {
        assert!(oferta(1, 1, "..\\secret.txt").is_none());
        assert!(oferta(1, MAX_ARQUIVO + 1, "a.txt").is_none());
        assert!(bloco(1, 0, &[1; TAM_BLOCO + 1]).is_none());
        assert!(le(&[0; 20]).is_none());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfertaPendente {
    pub id: u32,
    pub tamanho: u64,
    pub nome: String,
}

#[derive(Clone, Debug, Default)]
pub struct EstadoTransferencia {
    pub texto: String,
    pub progresso: Option<(u64, u64)>,
    pub oferta: Option<OfertaPendente>,
    pub ativa: bool,
}

struct PacotePendente {
    dados: Vec<u8>,
    enviado: Instant,
    tentativas: u8,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum FaseEnvio {
    EsperaAceite,
    Enviando,
    EsperaConclusao,
}
struct Envio {
    id: u32,
    nome: String,
    tamanho: u64,
    arquivo: File,
    fase: FaseEnvio,
    indice: u32,
    a_confirmar: BTreeMap<u32, PacotePendente>,
    hash: Sha256,
    bytes_confirmados: u64,
    ultimo_pacote: Instant,
    tentativas_pacote: u8,
}
struct Recebimento {
    id: u32,
    tamanho: u64,
    destino: PathBuf,
    temporario: PathBuf,
    arquivo: File,
    recebidos: Vec<bool>,
    proximos_hash: u32,
    fora_de_ordem: BTreeMap<u32, Vec<u8>>,
    hash: Sha256,
    bytes: u64,
}

/// Máquina de estado de uma transferência. Só aceite pacotes após autenticar e cifrar a sessão.
#[derive(Default)]
pub struct Gerenciador {
    estado: EstadoTransferencia,
    envio: Option<Envio>,
    recebimento: Option<Recebimento>,
    rejeicoes: VecDeque<u32>,
    concluida: VecDeque<(u32, bool)>,
    proximo_envio: Option<Instant>,
}

impl Gerenciador {
    pub fn estado(&self) -> EstadoTransferencia {
        self.estado.clone()
    }

    pub fn reset(&mut self) {
        self.envio = None;
        if let Some(r) = self.recebimento.take() {
            drop(r.arquivo);
            let _ = std::fs::remove_file(r.temporario);
        }
        self.estado = EstadoTransferencia::default();
    }

    pub fn iniciar_envio(&mut self, caminho: &Path) -> Result<Vec<u8>, String> {
        if self.envio.is_some() {
            return Err("já há um arquivo sendo enviado".into());
        }
        let metadata =
            std::fs::metadata(caminho).map_err(|e| format!("não abriu o arquivo: {e}"))?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_ARQUIVO {
            return Err("o arquivo deve ter entre 1 byte e 2 GB".into());
        }
        let nome = caminho
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("nome de arquivo inválido")?;
        let id = u32::from_le_bytes(crate::config::aleatorio::<4>());
        let arquivo = File::open(caminho).map_err(|e| format!("não abriu o arquivo: {e}"))?;
        let pacote = oferta(id, metadata.len(), nome).ok_or("nome de arquivo inválido")?;
        self.envio = Some(Envio {
            id,
            nome: nome.to_owned(),
            tamanho: metadata.len(),
            arquivo,
            fase: FaseEnvio::EsperaAceite,
            indice: 0,
            a_confirmar: BTreeMap::new(),
            hash: Sha256::new(),
            bytes_confirmados: 0,
            ultimo_pacote: Instant::now(),
            tentativas_pacote: 1,
        });
        self.estado = EstadoTransferencia {
            texto: format!("Aguardando aceite para enviar {nome}"),
            progresso: Some((0, metadata.len())),
            oferta: None,
            ativa: true,
        };
        Ok(pacote)
    }

    pub fn aceitar(&mut self, destino: &Path) -> Result<Vec<u8>, String> {
        let oferta = self
            .estado
            .oferta
            .clone()
            .ok_or("não há arquivo aguardando aceite")?;
        if self.recebimento.is_some() {
            return Err("já há um arquivo sendo recebido".into());
        }
        let pai = destino.parent().ok_or("pasta de destino inválida")?;
        if !pai.is_dir() {
            return Err("a pasta de destino não existe".into());
        }
        let base = destino
            .file_name()
            .ok_or("nome de destino inválido")?
            .to_string_lossy();
        let temporario = pai.join(format!(".{base}.silli-{:08x}.part", oferta.id));
        let arquivo = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&temporario)
            .map_err(|e| format!("não criou o arquivo temporário: {e}"))?;
        let n = oferta.tamanho.div_ceil(TAM_BLOCO as u64) as usize;
        self.recebimento = Some(Recebimento {
            id: oferta.id,
            tamanho: oferta.tamanho,
            destino: destino.to_path_buf(),
            temporario,
            arquivo,
            recebidos: vec![false; n],
            proximos_hash: 0,
            fora_de_ordem: BTreeMap::new(),
            hash: Sha256::new(),
            bytes: 0,
        });
        self.estado.texto = format!("Recebendo {}", oferta.nome);
        self.estado.progresso = Some((0, oferta.tamanho));
        self.estado.oferta = None;
        self.estado.ativa = true;
        Ok(decisao(oferta.id, true))
    }

    pub fn rejeitar(&mut self) -> Option<Vec<u8>> {
        let oferta = self.estado.oferta.take()?;
        self.rejeicoes.push_back(oferta.id);
        while self.rejeicoes.len() > 16 {
            self.rejeicoes.pop_front();
        }
        self.estado.texto = format!("Arquivo recusado: {}", oferta.nome);
        self.estado.ativa = false;
        Some(decisao(oferta.id, false))
    }

    pub fn cancelar(&mut self) -> Option<Vec<u8>> {
        let id = self
            .envio
            .as_ref()
            .map(|e| e.id)
            .or_else(|| self.recebimento.as_ref().map(|e| e.id))?;
        self.envio = None;
        if let Some(r) = self.recebimento.take() {
            drop(r.arquivo);
            let _ = std::fs::remove_file(r.temporario);
        }
        self.estado.texto = "Transferência cancelada".into();
        self.estado.ativa = false;
        Some(cancelar(id))
    }

    pub fn receber(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let Some(pacote) = le(bytes) else {
            return Vec::new();
        };
        let mut saida = Vec::new();
        match pacote {
            Pacote::Oferta { id, tamanho, nome } => {
                if self.recebimento.as_ref().is_some_and(|r| r.id == id) {
                    saida.push(decisao(id, true));
                } else if self.rejeicoes.contains(&id) {
                    saida.push(decisao(id, false));
                } else if self.estado.oferta.as_ref().is_some_and(|o| o.id == id) {
                } else if self.recebimento.is_none() && self.estado.oferta.is_none() {
                    self.estado.oferta = Some(OfertaPendente {
                        id,
                        tamanho,
                        nome: nome.clone(),
                    });
                    self.estado.texto =
                        format!("Pedido para receber {nome} ({})", bytes_humanos(tamanho));
                    self.estado.ativa = true;
                } else {
                    saida.push(decisao(id, false));
                }
            }
            Pacote::Decisao { id, aceitar } => {
                let mut recusado = None;
                if let Some(e) = self
                    .envio
                    .as_mut()
                    .filter(|e| e.id == id && e.fase == FaseEnvio::EsperaAceite)
                {
                    if aceitar {
                        e.fase = FaseEnvio::Enviando;
                        e.ultimo_pacote = Instant::now();
                        self.estado.texto = format!("Enviando {}", e.nome);
                    } else {
                        recusado = Some(e.nome.clone());
                    }
                }
                if let Some(nome) = recusado {
                    self.envio = None;
                    self.estado.texto = format!("O outro PC recusou {nome}");
                    self.estado.ativa = false;
                }
            }
            Pacote::Bloco { id, indice, dados } => {
                let mut erro = false;
                if let Some(r) = self.recebimento.as_mut().filter(|r| r.id == id) {
                    let total = r.recebidos.len() as u32;
                    if indice >= total {
                        return vec![cancelar(id)];
                    }
                    let esperado = (r.tamanho - (indice as u64 * TAM_BLOCO as u64))
                        .min(TAM_BLOCO as u64) as usize;
                    if dados.len() != esperado {
                        return vec![cancelar(id)];
                    }
                    if indice < r.proximos_hash {
                        saida.push(ack(id, indice));
                    } else if !r.recebidos[indice as usize] {
                        if r.arquivo
                            .seek(SeekFrom::Start(indice as u64 * TAM_BLOCO as u64))
                            .and_then(|_| r.arquivo.write_all(&dados))
                            .is_err()
                        {
                            erro = true;
                        } else {
                            r.recebidos[indice as usize] = true;
                            r.bytes += dados.len() as u64;
                            r.fora_de_ordem.insert(indice, dados);
                            while let Some(bloco) = r.fora_de_ordem.remove(&r.proximos_hash) {
                                r.hash.update(&bloco);
                                saida.push(ack(id, r.proximos_hash));
                                r.proximos_hash += 1;
                            }
                            self.estado.progresso = Some((r.bytes, r.tamanho));
                        }
                    }
                }
                if erro {
                    self.estado.texto = "Erro ao gravar o arquivo recebido".into();
                    if let Some(r) = self.recebimento.take() {
                        drop(r.arquivo);
                        let _ = std::fs::remove_file(r.temporario);
                    }
                    self.estado.ativa = false;
                    return vec![concluido(id, false)];
                }
            }
            Pacote::Ack { id, indice } => {
                if let Some(e) = self.envio.as_mut().filter(|e| e.id == id) {
                    if let Some(p) = e.a_confirmar.remove(&indice) {
                        e.bytes_confirmados += p.dados.len() as u64;
                    }
                    self.estado.progresso = Some((e.bytes_confirmados, e.tamanho));
                }
            }
            Pacote::Fim { id, sha256 } => {
                let digest = self
                    .recebimento
                    .as_ref()
                    .filter(|r| {
                        r.id == id
                            && r.recebidos.iter().all(|b| *b)
                            && r.proximos_hash == r.recebidos.len() as u32
                    })
                    .map(|r| <[u8; 32]>::from(r.hash.clone().finalize()));
                if let Some(digest) = digest {
                    let ok = if digest == sha256 {
                        self.finaliza_recebimento()
                    } else {
                        if let Some(r) = self.recebimento.take() {
                            drop(r.arquivo);
                            let _ = std::fs::remove_file(r.temporario);
                        }
                        false
                    };
                    self.concluida.push_back((id, ok));
                    while self.concluida.len() > 16 {
                        self.concluida.pop_front();
                    }
                    let total = self.estado.progresso.map(|p| p.1).unwrap_or(0);
                    self.estado.texto = if ok {
                        "Arquivo recebido e verificado".into()
                    } else {
                        "O arquivo chegou incompleto ou não passou na verificação".into()
                    };
                    self.estado.progresso = Some((total, total));
                    self.estado.ativa = false;
                    saida.push(concluido(id, ok));
                } else if let Some((_, ok)) = self.concluida.iter().find(|(i, _)| *i == id) {
                    saida.push(concluido(id, *ok));
                }
            }
            Pacote::Concluido { id, sucesso } => {
                let finalizado = self
                    .envio
                    .as_ref()
                    .filter(|e| e.id == id && e.fase == FaseEnvio::EsperaConclusao)
                    .map(|e| (e.nome.clone(), e.tamanho, e.bytes_confirmados));
                if let Some((nome, tamanho, confirmados)) = finalizado {
                    self.estado.texto = if sucesso {
                        format!("{nome} enviado e verificado")
                    } else {
                        "O outro PC não conseguiu verificar o arquivo".into()
                    };
                    self.estado.progresso =
                        Some((if sucesso { tamanho } else { confirmados }, tamanho));
                    self.envio = None;
                    self.estado.ativa = false;
                }
            }
            Pacote::Cancelar { id } => {
                if self.envio.as_ref().is_some_and(|e| e.id == id) {
                    self.envio = None;
                }
                if self.recebimento.as_ref().is_some_and(|r| r.id == id) {
                    if let Some(r) = self.recebimento.take() {
                        drop(r.arquivo);
                        let _ = std::fs::remove_file(r.temporario);
                    }
                }
                self.estado.texto = "O outro PC cancelou a transferência".into();
                self.estado.ativa = false;
            }
        }
        saida
    }

    fn finaliza_recebimento(&mut self) -> bool {
        let Some(r) = self.recebimento.take() else {
            return false;
        };
        if r.arquivo.set_len(r.tamanho).is_err() || r.arquivo.sync_all().is_err() {
            drop(r.arquivo);
            let _ = std::fs::remove_file(r.temporario);
            return false;
        }
        drop(r.arquivo);
        let backup = r.destino.with_file_name(format!(
            "{}.silli-backup-{:08x}",
            r.destino.file_name().unwrap_or_default().to_string_lossy(),
            r.id
        ));
        let tinha = r.destino.exists();
        if tinha {
            // Never delete a previous backup to make room: it may be the user's only copy.
            if backup.exists() {
                let _ = std::fs::remove_file(&r.temporario);
                return false;
            }
            if std::fs::rename(&r.destino, &backup).is_err() {
                let _ = std::fs::remove_file(&r.temporario);
                return false;
            }
        }
        if std::fs::rename(&r.temporario, &r.destino).is_err() {
            if tinha {
                let _ = std::fs::rename(&backup, &r.destino);
            }
            let _ = std::fs::remove_file(&r.temporario);
            return false;
        }
        if tinha {
            let _ = std::fs::remove_file(backup);
        }
        true
    }

    pub fn tick(&mut self) -> Vec<Vec<u8>> {
        let now = Instant::now();
        let mut out = Vec::new();
        let Some(e) = self.envio.as_mut() else {
            return out;
        };
        match e.fase {
            FaseEnvio::EsperaAceite => {
                if e.ultimo_pacote.elapsed() >= Duration::from_millis(700) {
                    if e.tentativas_pacote >= 24 {
                        self.estado.texto = "Sem resposta ao pedido de arquivo".into();
                        self.envio = None;
                        self.estado.ativa = false;
                    } else {
                        out.push(oferta(e.id, e.tamanho, &e.nome).unwrap());
                        e.ultimo_pacote = now;
                        e.tentativas_pacote += 1;
                    }
                }
            }
            FaseEnvio::Enviando => {
                for (indice, pendente) in &mut e.a_confirmar {
                    if pendente.enviado.elapsed() >= Duration::from_millis(450)
                        && pendente.tentativas < 12
                    {
                        if let Some(packet) = bloco(e.id, *indice, &pendente.dados) {
                            out.push(packet);
                        }
                        pendente.enviado = now;
                        pendente.tentativas += 1;
                    }
                }
                if e.a_confirmar.values().any(|p| {
                    p.tentativas >= 12 && p.enviado.elapsed() >= Duration::from_millis(450)
                }) {
                    out.push(cancelar(e.id));
                    self.estado.texto = "A rede não confirmou os blocos; envio cancelado".into();
                    self.envio = None;
                    self.estado.ativa = false;
                    return out;
                }
                let total = e.tamanho.div_ceil(TAM_BLOCO as u64) as u32;
                let mut novos = 0;
                if self.proximo_envio.is_none_or(|t| now >= t) {
                    while e.indice < total && e.a_confirmar.len() < 128 && novos < 7 {
                        let n = (e.tamanho - e.indice as u64 * TAM_BLOCO as u64)
                            .min(TAM_BLOCO as u64) as usize;
                        let mut dados = vec![0; n];
                        if e.arquivo.read_exact(&mut dados).is_err() {
                            out.push(cancelar(e.id));
                            self.estado.texto = "Erro ao ler o arquivo; envio cancelado".into();
                            self.envio = None;
                            self.estado.ativa = false;
                            return out;
                        }
                        e.hash.update(&dados);
                        out.push(bloco(e.id, e.indice, &dados).unwrap());
                        e.a_confirmar.insert(
                            e.indice,
                            PacotePendente {
                                dados,
                                enviado: now,
                                tentativas: 1,
                            },
                        );
                        e.indice += 1;
                        novos += 1;
                    }
                    if novos > 0 {
                        self.proximo_envio = Some(now + Duration::from_millis(8));
                    }
                }
                if e.indice == total && e.a_confirmar.is_empty() {
                    let hash: [u8; 32] = e.hash.clone().finalize().into();
                    out.push(fim(e.id, hash));
                    e.fase = FaseEnvio::EsperaConclusao;
                    e.ultimo_pacote = now;
                    e.tentativas_pacote = 1;
                }
            }
            FaseEnvio::EsperaConclusao => {
                if e.ultimo_pacote.elapsed() >= Duration::from_millis(700) {
                    if e.tentativas_pacote >= 24 {
                        self.estado.texto =
                            "O arquivo foi enviado, mas não chegou confirmação final".into();
                        self.envio = None;
                        self.estado.ativa = false;
                    } else {
                        let hash: [u8; 32] = e.hash.clone().finalize().into();
                        out.push(fim(e.id, hash));
                        e.ultimo_pacote = now;
                        e.tentativas_pacote += 1;
                    }
                }
            }
        }
        out
    }
}

pub fn bytes_humanos(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

#[cfg(test)]
mod transferencia_tests {
    use super::*;

    #[test]
    fn arquivo_pequeno_termina_com_hash_e_aceite_explicito() {
        let id = u32::from_le_bytes(crate::config::aleatorio::<4>());
        let dir = std::env::temp_dir().join(format!("silli-transfer-test-{id:08x}"));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("origem.bin");
        let target = dir.join("recebido.bin");
        let bytes: Vec<u8> = (0..2301).map(|i| (i % 251) as u8).collect();
        std::fs::write(&source, &bytes).unwrap();
        let mut tx = Gerenciador::default();
        let mut rx = Gerenciador::default();
        let offer = tx.iniciar_envio(&source).unwrap();
        assert!(rx.receber(&offer).is_empty());
        let save = rx.aceitar(&target).unwrap();
        tx.receber(&save);
        let mut complete = false;
        for _ in 0..500 {
            for packet in tx.tick() {
                for response in rx.receber(&packet) {
                    tx.receber(&response);
                }
            }
            if !tx.estado().ativa {
                complete = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            complete,
            "transferência não concluiu: {}",
            tx.estado().texto
        );
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert!(tx.estado().texto.contains("verificado"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hash_invalido_apaga_temporario_e_libera_proxima_transferencia() {
        let id = u32::from_le_bytes(crate::config::aleatorio::<4>());
        let dir = std::env::temp_dir().join(format!("silli-transfer-bad-hash-{id:08x}"));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("recebido.bin");
        let dados = b"conteudo de teste";
        let mut rx = Gerenciador::default();
        let offer = oferta(42, dados.len() as u64, "origem.bin").unwrap();
        assert!(rx.receber(&offer).is_empty());
        rx.aceitar(&target).unwrap();
        rx.receber(&bloco(42, 0, dados).unwrap());
        let retorno = rx.receber(&fim(42, [0; 32]));
        assert_eq!(
            le(&retorno[0]),
            Some(Pacote::Concluido {
                id: 42,
                sucesso: false
            })
        );
        assert!(rx.recebimento.is_none());
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
