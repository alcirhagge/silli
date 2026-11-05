//! Utilitários comuns.

use socket2::{Domain, Protocol, Socket, Type};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::net::{IpAddr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub fn opcao<'a>(args: &'a [String], nome: &str) -> Option<&'a str> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)).map(String::as_str)
}

pub fn num<T: std::str::FromStr>(args: &[String], nome: &str, padrao: T) -> io::Result<T> {
    match opcao(args, nome) {
        None => Ok(padrao),
        Some(v) => v.parse().map_err(|_| io::Error::new(ErrorKind::InvalidInput, format!("valor inválido em {nome}: {v}"))),
    }
}

pub fn abre(local: SocketAddr, rcv: usize, snd: usize) -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::for_address(local), Type::DGRAM, Some(Protocol::UDP))?;
    let _ = s.set_recv_buffer_size(rcv);
    let _ = s.set_send_buffer_size(snd);
    s.bind(&local.into())?;
    Ok(s.into())
}

pub fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

pub fn resolve(txt: &str, porta_padrao: u16) -> Option<SocketAddr> {
    txt.parse::<SocketAddr>().ok().or_else(|| (txt, porta_padrao).to_socket_addrs().ok()?.find(|a| a.is_ipv4()).or_else(|| txt.to_socket_addrs().ok()?.find(|a| a.is_ipv4())))
}

/// IP desta máquina na interface que chega em `destino` (sem mandar pacote nenhum).
pub fn ip_local(destino: SocketAddr) -> Option<std::net::Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(destino).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

pub fn candidato_local(destino: SocketAddr, porta: u16) -> Vec<SocketAddrV4> {
    ip_local(destino).map(|ip| vec![SocketAddrV4::new(ip, porta)]).unwrap_or_default()
}

/// Procura um arquivo de apoio (ffmpeg.exe, DLLs): ao lado do programa, depois nas pastas do projeto.
pub fn acha_arquivo(nome: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join(nome), dir.join("../../ferramentas").join(nome), dir.join("../../ferramentas/ffmpeg-shared/bin").join(nome)]
        .into_iter()
        .find(|p| p.exists())
}

/// Processo filho que morre junto com a gente.
pub struct Filho(pub Child);
impl Drop for Filho {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Lê o stderr do ffmpeg: repassa avisos/erros e pesca a resolução da captura.
pub fn vigia_stderr(filho: &mut Child, rotulo: &'static str, dims: Option<Arc<(AtomicU32, AtomicU32)>>) {
    let Some(err) = filho.stderr.take() else { return };
    std::thread::spawn(move || {
        for linha in BufReader::new(err).lines().map_while(Result::ok) {
            if let Some(d) = &dims {
                if d.0.load(Ordering::Relaxed) == 0 && linha.contains("Stream #") && linha.contains("Video:") {
                    if let Some((w, h)) = acha_resolucao(&linha) {
                        d.1.store(h, Ordering::Relaxed);
                        d.0.store(w, Ordering::Relaxed);
                    }
                }
            }
            if linha.contains("[warning]") || linha.contains("[error]") || linha.contains("[fatal]") {
                eprintln!("[{rotulo}] {}", linha.trim());
            }
        }
    });
}

fn acha_resolucao(linha: &str) -> Option<(u32, u32)> {
    linha.split([' ', ',', '[', ']']).find_map(|t| {
        let (a, b) = t.split_once('x')?;
        let (w, h) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
        (w >= 160 && h >= 120 && w <= 16384 && h <= 16384).then_some((w, h))
    })
}
