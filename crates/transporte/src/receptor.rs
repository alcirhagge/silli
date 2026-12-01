//! Lado de quem recebe: aceita a sessão, monta os quadros, mede a fila e manda retorno a cada 50 ms.

use crate::cifra::{eh_cifrado, Cifra};
use crate::montador::{Evento, Montador, Quadro};
use crate::pacote::*;
use crate::relogio::{agora_us, BaseMinima};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

pub enum EventoRx {
    NovaSessao(SocketAddr, u32),
    Quadro(Quadro),
    Perdidos(u32),
    /// A sessão ficou 2 s em silêncio e foi encerrada (os números finais vêm junto).
    FimSessao(Box<SessaoRx>),
    /// Pacote do par que não é do transporte (ex.: ACK do canal de entrada).
    Outro(Vec<u8>),
    /// Pacote de outro protocolo, de qualquer endereço (ex.: respostas do ponto de encontro).
    Externo(SocketAddr, Vec<u8>),
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn filtra_origem_antes_de_abrir_sessao() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let destino = socket.local_addr().unwrap();
        let par = UdpSocket::bind("127.0.0.1:0").unwrap();
        let origem = par.local_addr().unwrap();
        let mut rx = Receptor::new(socket);
        let espera = Duration::from_millis(100);

        par.send_to(&ola(OLA, 1), destino).unwrap();
        assert!(rx.passo_filtrado(espera, |_| false).unwrap().is_empty());
        assert!(rx.sessao.is_none());

        par.send_to(&ola(OLA, 1), destino).unwrap();
        let eventos = rx.passo_filtrado(espera, |de| de == origem).unwrap();
        assert!(matches!(eventos.as_slice(), [EventoRx::NovaSessao(de, 1)] if *de == origem));
    }
}

pub struct SessaoRx {
    pub par: SocketAddr,
    pub id: u32,
    pub mont: Montador,
    base_pacote: BaseMinima,
    base_quadro: BaseMinima,
    seq_ref: Option<u32>,
    maior_seq: Option<u32>,
    recebidos_int: u32,
    bytes_int: u64,
    fila_soma: u64,
    fila_n: u64,
    eco_ts: u64,
    eco_chegada: u64,
    pub ok: u32,
    pub recuperados: u32,
    pub perdidos: u32,
    pub inicio: u64,
    pub ultimo_pacote: u64,
    prox_retorno: u64,
    pub bytes_total: u64,
    /// Amostras acumuladas desde a última vez que o dono esvaziou (painel por segundo).
    pub filas: Vec<u64>,
    pub atrasos: Vec<u64>,
    pub bytes_janela: u64,
    /// Criptografia da sessão (depois do aperto de mão).
    cifra: Option<Cifra>,
    /// Chaves já combinadas, esperando o outro lado confirmar: o primeiro pacote cifrado que abrir
    /// com elas liga a cifra (não depende do "aceito" chegar).
    cifra_preparada: Option<Cifra>,
}

impl SessaoRx {
    fn new(par: SocketAddr, id: u32, agora: u64, prazo_us: u64) -> Self {
        Self {
            par,
            id,
            mont: Montador::new(prazo_us),
            base_pacote: BaseMinima::default(),
            base_quadro: BaseMinima::default(),
            seq_ref: None,
            maior_seq: None,
            recebidos_int: 0,
            bytes_int: 0,
            fila_soma: 0,
            fila_n: 0,
            eco_ts: 0,
            eco_chegada: 0,
            ok: 0,
            recuperados: 0,
            perdidos: 0,
            inicio: agora,
            ultimo_pacote: agora,
            prox_retorno: agora + 50_000,
            bytes_total: 0,
            filas: Vec::new(),
            atrasos: Vec::new(),
            bytes_janela: 0,
            cifra: None,
            cifra_preparada: None,
        }
    }

    /// Atraso do quadro além do melhor caso (µs), pro quadro que acabou de ser entregue.
    pub fn registra_atraso(&mut self, q: &Quadro, agora: u64) -> u64 {
        self.base_quadro.registra(q.completo_us as i64 - q.ts_quadro as i64, agora)
    }
}

pub struct Receptor {
    sock: UdpSocket,
    buf: Vec<u8>,
    pub sessao: Option<SessaoRx>,
    pub prazo_us: u64,
    pub silencio_us: u64,
}

impl Receptor {
    pub fn new(sock: UdpSocket) -> Self {
        Self { sock, buf: vec![0u8; 65536], sessao: None, prazo_us: 60_000, silencio_us: 2_000_000 }
    }

    /// Manda um pacote qualquer pra qualquer endereço, pelo mesmo socket (ex.: ponto de encontro —
    /// assim o NAT abre o mesmo buraco que a sessão vai usar).
    pub fn envia_para(&self, b: &[u8], para: SocketAddr) {
        let _ = self.sock.send_to(b, para);
    }

    /// Manda um pacote qualquer pro par da sessão atual (ex.: mouse/teclado). false se não há sessão.
    /// Com cifra ativa, sai selado.
    pub fn envia_ao_par(&mut self, b: &[u8]) -> bool {
        match self.sessao.as_mut() {
            Some(s) => match s.cifra.as_mut() {
                Some(c) => self.sock.send_to(&c.sela(b), s.par).is_ok(),
                None => self.sock.send_to(b, s.par).is_ok(),
            },
            None => false,
        }
    }

    /// Liga a criptografia na sessão atual (depois do aperto de mão).
    pub fn ativa_cifra(&mut self, c: Cifra) {
        if let Some(s) = self.sessao.as_mut() {
            s.cifra = Some(c);
        }
    }

    /// Deixa as chaves prontas: liga sozinha no primeiro pacote cifrado do par que abrir com elas.
    pub fn prepara_cifra(&mut self, c: Cifra) {
        if let Some(s) = self.sessao.as_mut() {
            s.cifra_preparada = Some(c);
        }
    }

    /// Encerra a sessão atual aqui mesmo (sem esperar o silêncio de 2 s).
    pub fn encerra(&mut self) -> Option<SessaoRx> {
        self.sessao.take()
    }

    /// Liga a cifra preparada (ex.: chegou o "aceito").
    pub fn confirma_cifra(&mut self) {
        if let Some(s) = self.sessao.as_mut() {
            if let Some(c) = s.cifra_preparada.take() {
                s.cifra = Some(c);
            }
        }
    }

    pub fn cifrado(&self) -> bool {
        self.sessao.as_ref().is_some_and(|s| s.cifra.is_some())
    }

    /// Recebe no máximo um pacote (esperando até `espera`) e faz a manutenção: entrega quadros,
    /// manda retorno, encerra sessão parada.
    pub fn passo(&mut self, espera: Duration) -> io::Result<Vec<EventoRx>> {
        self.passo_filtrado(espera, |_| true)
    }

    /// Restringe quais origens podem iniciar uma sessão, sem filtrar os pacotes de descoberta.
    pub fn passo_filtrado(&mut self, espera: Duration, aceita: impl Fn(SocketAddr) -> bool) -> io::Result<Vec<EventoRx>> {
        let mut ev = Vec::new();
        self.sock.set_read_timeout(Some(espera.max(Duration::from_millis(1))))?;
        match self.sock.recv_from(&mut self.buf) {
            Ok((n, de)) => {
                let chegada = agora_us();
                let do_par = matches!(&self.sessao, Some(s) if s.par == de);
                let cifrada = self.sessao.as_ref().is_some_and(|s| s.cifra.is_some());
                // Com cifra ativa, do par só vale o que abrir; aberto do par é ignorado.
                let aberto;
                let veio_cifrado = eh_cifrado(&self.buf[..n]);
                let pkt: Option<&[u8]> = if tipo(&self.buf[..n]).is_none() {
                    ev.push(EventoRx::Externo(de, self.buf[..n].to_vec()));
                    None
                } else if veio_cifrado {
                    let r = match self.sessao.as_mut() {
                        Some(s) if do_par => {
                            if let Some(c) = s.cifra.as_mut() {
                                c.abre(&self.buf[..n])
                            } else if let Some(mut c) = s.cifra_preparada.take() {
                                // Cifra preparada: o primeiro pacote do par que abrir com ela a liga.
                                match c.abre(&self.buf[..n]) {
                                    Some(v) => {
                                        s.cifra = Some(c);
                                        Some(v)
                                    }
                                    None => {
                                        s.cifra_preparada = Some(c);
                                        None
                                    }
                                }
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    match r {
                        Some(v) => {
                            aberto = v;
                            Some(&aberto[..])
                        }
                        None => None,
                    }
                } else if do_par && cifrada {
                    None
                } else {
                    Some(&self.buf[..n])
                };
                let n_pkt = pkt.map_or(0, |p| p.len());
                if let Some(pkt) = pkt {
                    if let Some((OLA, id)) = le_ola(pkt) {
                        let nova = !matches!(&self.sessao, Some(s) if s.id == id && s.par == de);
                        // Sessão cifrada ativa não é "sequestrada" por um OLA aberto de outro lugar:
                        // só cede depois que ela ficar em silêncio.
                        let protegida = matches!(&self.sessao, Some(s) if s.cifra.is_some() && chegada.saturating_sub(s.ultimo_pacote) < self.silencio_us);
                        if nova && !protegida && aceita(de) {
                            if let Some(velha) = self.sessao.take() {
                                ev.push(EventoRx::FimSessao(Box::new(velha)));
                            }
                            self.sessao = Some(SessaoRx::new(de, id, chegada, self.prazo_us));
                            ev.push(EventoRx::NovaSessao(de, id));
                            let _ = self.sock.send_to(&ola(OLA_RESP, id), de);
                        } else if !nova {
                            let s = self.sessao.as_mut().unwrap();
                            s.ultimo_pacote = chegada; // "estou vivo" da tela parada
                            let resp = ola(OLA_RESP, id);
                            let _ = match (veio_cifrado, s.cifra.as_mut()) {
                                (true, Some(c)) => self.sock.send_to(&c.sela(&resp), de),
                                _ => self.sock.send_to(&resp, de),
                            };
                        }
                    } else if do_par && matches!(tipo(pkt), Some(t) if t != DADO && t != OLA && t != OLA_RESP) {
                        if let Some(s) = self.sessao.as_mut() {
                            s.ultimo_pacote = chegada;
                        }
                        ev.push(EventoRx::Outro(pkt.to_vec()));
                    } else if let (Some(s), Some(c)) = (self.sessao.as_mut(), CabDado::le(pkt)) {
                        if de == s.par {
                            let n = n_pkt;
                        s.ultimo_pacote = chegada;
                        if s.seq_ref.is_none() {
                            s.seq_ref = Some(c.seq.wrapping_sub(1));
                        }
                        if s.maior_seq.is_none_or(|m| (c.seq.wrapping_sub(m) as i32) > 0) {
                            s.maior_seq = Some(c.seq);
                        }
                        s.recebidos_int += 1;
                        s.bytes_int += n as u64;
                        s.bytes_total += n as u64;
                        s.bytes_janela += n as u64;
                        let fila = s.base_pacote.registra(chegada as i64 - c.ts_pacote as i64, chegada);
                        s.fila_soma += fila;
                        s.fila_n += 1;
                        s.filas.push(fila);
                        s.eco_ts = c.ts_pacote;
                        s.eco_chegada = chegada;
                            s.mont.recebe(&c, &pkt[CAB_DADO..n], chegada);
                        }
                    }
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }

        let agora = agora_us();
        let Some(s) = self.sessao.as_mut() else { return Ok(ev) };

        for e in s.mont.colhe(agora) {
            match e {
                Evento::Entregue(q) => {
                    s.ok += 1;
                    if q.recuperado {
                        s.recuperados += 1;
                    }
                    let a = s.registra_atraso(&q, agora);
                    s.atrasos.push(a);
                    ev.push(EventoRx::Quadro(q));
                }
                Evento::Perdidos(_, n) => {
                    s.perdidos += n;
                    ev.push(EventoRx::Perdidos(n));
                }
            }
        }

        if agora >= s.prox_retorno {
            let esperados = match (s.seq_ref, s.maior_seq) {
                (Some(r), Some(m)) => m.wrapping_sub(r),
                _ => 0,
            };
            let ret = Retorno {
                esperados,
                recebidos: s.recebidos_int,
                bytes: s.bytes_int.min(u32::MAX as u64) as u32,
                intervalo_us: 50_000,
                fila_us: if s.fila_n > 0 { (s.fila_soma / s.fila_n) as u32 } else { 0 },
                eco_ts: s.eco_ts,
                segurou_us: agora.saturating_sub(s.eco_chegada) as u32,
                quadros_ok: s.ok,
                recuperados: s.recuperados,
                perdidos: s.perdidos,
            };
            let b = ret.bytes();
            let _ = match s.cifra.as_mut() {
                Some(c) => self.sock.send_to(&c.sela(&b), s.par),
                None => self.sock.send_to(&b, s.par),
            };
            s.seq_ref = s.maior_seq;
            s.recebidos_int = 0;
            s.bytes_int = 0;
            s.fila_soma = 0;
            s.fila_n = 0;
            s.prox_retorno += 50_000;
            if s.prox_retorno < agora {
                s.prox_retorno = agora + 50_000;
            }
        }

        if agora.saturating_sub(s.ultimo_pacote) > self.silencio_us {
            ev.push(EventoRx::FimSessao(Box::new(self.sessao.take().unwrap())));
        }
        Ok(ev)
    }
}
