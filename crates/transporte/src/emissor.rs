//! Lado de quem envia: abre a sessão, enfileira quadros, solta os pacotes no ritmo e lê os retornos.

use crate::cifra::{eh_cifrado, Cifra};
use crate::controle::Controle;
use crate::fec;
use crate::pacote::*;
use crate::relogio::agora_us;
use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ConfigEmissor {
    pub inicial_bps: f64,
    pub min_bps: f64,
    pub max_bps: f64,
    /// Os pedaços saem a `ritmo` × a taxa alvo (rajada controlada).
    pub ritmo: f64,
    /// Fração de pacotes descartados de propósito (teste de FEC). 0 = nenhum.
    pub perda_sim: f64,
    /// Pula o quadro novo se já houver mais que isso (ms) parado na fila local. None = nunca pula
    /// (vídeo de verdade não pode pular: os quadros seguintes dependem dele).
    pub pular_acima_ms: Option<f64>,
}

impl Default for ConfigEmissor {
    fn default() -> Self {
        Self {
            inicial_bps: 10e6,
            min_bps: 1e6,
            max_bps: 100e6,
            ritmo: 3.0,
            perda_sim: 0.0,
            pular_acima_ms: Some(50.0),
        }
    }
}

pub struct Emissor {
    sock: UdpSocket,
    par: SocketAddr,
    pub sessao: u32,
    pub ctl: Controle,
    cfg: ConfigEmissor,
    fila: VecDeque<Vec<u8>>,
    bytes_fila: usize,
    numero: u32,
    seq: u32,
    tokens: f64,
    ultimo_token: u64,
    sorteio: u64,
    buf: Vec<u8>,
    pub ultimo_retorno: Option<Retorno>,
    /// RTTs medidos desde a última vez que alguém esvaziou (pra painel).
    pub rtts: Vec<u64>,
    pub bytes_enviados: u64,
    pub quadros_enviados: u64,
    pub quadros_pulados: u64,
    ultimo_envio: u64,
    /// Pacotes do outro lado que não são do transporte (ex.: mouse/teclado). Quem usa esvazia.
    pub outros: VecDeque<Vec<u8>>,
    /// Última vez (µs) que chegou qualquer coisa do outro lado — pra saber se ele sumiu.
    pub ultimo_contato_us: u64,
    /// Depois do aperto de mão, tudo que sai é selado e tudo que entra precisa abrir.
    cifra: Option<Cifra>,
}

/// Sem nada pra mandar por esse tempo, manda um OLA: mantém o buraco do NAT aberto
/// e avisa o receptor que a sessão continua (tela parada não é desconexão).
const VIVO_US: u64 = 1_000_000;

impl Emissor {
    /// Abre a sessão com quem escuta (5 tentativas de 700 ms). Também abre o buraco do NAT.
    pub fn conecta(sock: UdpSocket, par: SocketAddr, cfg: ConfigEmissor) -> io::Result<Self> {
        Self::conecta_algum(sock, &[par], cfg, Duration::from_millis(3500))
    }

    /// Manda OLA pra todos os candidatos ao mesmo tempo (a cada 250 ms) e fica com o primeiro que
    /// responder. Os candidatos vêm do ponto de encontro, endereços internos primeiro.
    pub fn conecta_algum(
        sock: UdpSocket,
        candidatos: &[SocketAddr],
        cfg: ConfigEmissor,
        limite: Duration,
    ) -> io::Result<Self> {
        let sessao = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(7)
            | 1;
        let mut buf = vec![0u8; 65536];
        sock.set_nonblocking(false)?;
        sock.set_read_timeout(Some(Duration::from_millis(50)))?;
        let inicio = std::time::Instant::now();
        let mut ultimo_envio: Option<std::time::Instant> = None;
        let mut achou: Option<SocketAddr> = None;
        while achou.is_none() && inicio.elapsed() < limite {
            if ultimo_envio.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                for c in candidatos {
                    let _ = sock.send_to(&ola(OLA, sessao), c);
                }
                ultimo_envio = Some(std::time::Instant::now());
            }
            if let Ok((n, de)) = sock.recv_from(&mut buf) {
                if le_ola(&buf[..n]) == Some((OLA_RESP, sessao)) {
                    achou = Some(de);
                }
            }
        }
        let Some(par) = achou else {
            let lista: Vec<String> = candidatos.iter().map(|c| c.to_string()).collect();
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                format!("ninguém respondeu ({})", lista.join(", ")),
            ));
        };
        sock.set_nonblocking(true)?;
        let agora = agora_us();
        Ok(Self {
            sock,
            par,
            sessao,
            ctl: Controle::new(cfg.inicial_bps, cfg.min_bps, cfg.max_bps),
            sorteio: (sessao as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            cfg,
            fila: VecDeque::new(),
            bytes_fila: 0,
            numero: 0,
            seq: 0,
            tokens: 0.0,
            ultimo_token: agora,
            buf,
            ultimo_retorno: None,
            rtts: Vec::new(),
            bytes_enviados: 0,
            quadros_enviados: 0,
            quadros_pulados: 0,
            ultimo_envio: agora,
            outros: VecDeque::new(),
            ultimo_contato_us: agora,
            cifra: None,
        })
    }

    fn sorteia(&mut self) -> f64 {
        let mut x = self.sorteio;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.sorteio = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn fila_bytes(&self) -> usize {
        self.bytes_fila
    }

    /// Fatia o quadro, calcula o reparo e enfileira. Devolve false se o quadro foi pulado.
    pub fn envia_quadro(&mut self, dados: &[u8], ts_quadro: u64) -> bool {
        if let Some(lim) = self.cfg.pular_acima_ms {
            if self.bytes_fila as f64 > self.ctl.alvo_bps / 8.0 * lim / 1000.0 {
                self.quadros_pulados += 1;
                return false;
            }
        }
        let (orig, rep) = fec::fatia(dados, self.ctl.fec);
        let (k, m) = (orig.len() as u16, rep.len() as u16);
        for (i, p) in orig.iter().chain(rep.iter()).enumerate() {
            let mut b = vec![0u8; CAB_DADO + PEDACO];
            CabDado {
                quadro: self.numero,
                indice: i as u16,
                k,
                m,
                tam_quadro: dados.len() as u32,
                seq: 0,
                ts_quadro,
                ts_pacote: 0,
            }
            .escreve(&mut b);
            b[CAB_DADO..].copy_from_slice(p);
            self.bytes_fila += b.len();
            self.fila.push_back(b);
        }
        self.numero = self.numero.wrapping_add(1);
        self.quadros_enviados += 1;
        true
    }

    fn taxa_bytes_por_us(&self) -> f64 {
        self.ctl.alvo_bps * self.cfg.ritmo / 8.0 / 1e6
    }

    /// Solta o que o ritmo deixa e processa os retornos que chegaram. Chamar em laço.
    pub fn bombeia(&mut self) -> io::Result<()> {
        let t = agora_us();
        let taxa = self.taxa_bytes_por_us();
        let teto = (taxa * 5000.0).max(2.0 * (CAB_DADO + PEDACO) as f64);
        self.tokens = (self.tokens + t.saturating_sub(self.ultimo_token) as f64 * taxa).min(teto);
        self.ultimo_token = t;

        while let Some(len) = self.fila.front().map(Vec::len) {
            if self.tokens < len as f64 {
                break;
            }
            let descarta = self.cfg.perda_sim > 0.0 && self.sorteia() < self.cfg.perda_sim;
            let b = self.fila.front_mut().unwrap();
            CabDado::carimba(b, self.seq, agora_us());
            if !descarta {
                let selado;
                let saida: &[u8] = match self.cifra.as_mut() {
                    Some(c) => {
                        selado = c.sela(b);
                        &selado
                    }
                    None => b,
                };
                if let Err(e) = self.sock.send_to(saida, self.par) {
                    if e.kind() == ErrorKind::WouldBlock {
                        break; // placa cheia: tenta de novo na próxima volta
                    }
                }
            }
            self.seq = self.seq.wrapping_add(1);
            self.tokens -= len as f64;
            self.bytes_fila -= len;
            self.bytes_enviados += len as u64;
            self.ultimo_envio = t;
            self.fila.pop_front();
        }
        if self.fila.is_empty() && t.saturating_sub(self.ultimo_envio) > VIVO_US {
            self.envia_cru(&ola(OLA, self.sessao));
            self.ultimo_envio = t;
        }

        loop {
            match self.sock.recv_from(&mut self.buf) {
                Ok((n, de)) if de == self.par => {
                    // Com cifra ativa: só vale o que abrir. Sem: só o que vier aberto.
                    let aberto;
                    let pkt: &[u8] = match self.cifra.as_mut() {
                        Some(c) => match c.abre(&self.buf[..n]) {
                            Some(v) => {
                                aberto = v;
                                &aberto
                            }
                            None => continue,
                        },
                        None if eh_cifrado(&self.buf[..n]) => continue,
                        None => &self.buf[..n],
                    };
                    self.ultimo_contato_us = agora_us();
                    if let Some(r) = Retorno::le(pkt) {
                        let agora = agora_us();
                        self.ctl.retorno(&r, agora);
                        if r.eco_ts > 0 {
                            self.rtts.push(
                                agora
                                    .saturating_sub(r.eco_ts)
                                    .saturating_sub(r.segurou_us as u64),
                            );
                        }
                        self.ultimo_retorno = Some(r);
                    } else if matches!(tipo(pkt), Some(t) if t != OLA_RESP)
                        && self.outros.len() < 1024
                    {
                        self.outros.push_back(pkt.to_vec());
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::Interrupted
                    ) =>
                {
                    continue
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Com quem a sessão foi aberta (o candidato que respondeu primeiro).
    pub fn par(&self) -> SocketAddr {
        self.par
    }

    /// Manda um pacote qualquer direto pro outro lado (fora da fila de vídeo; ex.: ACK de entrada).
    /// Com cifra ativa, sai selado.
    pub fn envia_cru(&mut self, b: &[u8]) {
        match self.cifra.as_mut() {
            Some(c) => {
                let s = c.sela(b);
                let _ = self.sock.send_to(&s, self.par);
            }
            None => {
                let _ = self.sock.send_to(b, self.par);
            }
        }
    }

    /// Liga a criptografia (depois do aperto de mão). A partir daqui, pacote aberto do par é ignorado.
    pub fn ativa_cifra(&mut self, c: Cifra) {
        self.cifra = Some(c);
    }

    pub fn cifrado(&self) -> bool {
        self.cifra.is_some()
    }

    /// Quantos µs até o próximo pacote poder sair (0 = já; u64::MAX = fila vazia).
    pub fn folga_us(&self) -> u64 {
        match self.fila.front() {
            None => u64::MAX,
            Some(b) => {
                ((b.len() as f64 - self.tokens).max(0.0) / self.taxa_bytes_por_us().max(1e-9))
                    as u64
            }
        }
    }
}
