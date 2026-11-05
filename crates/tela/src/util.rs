//! Utilitários comuns.

use socket2::{Domain, Protocol, Socket, Type};
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;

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

/// Procura uma DLL ou outro arquivo de apoio: ao lado do programa, depois nas pastas do projeto.
pub fn acha_arquivo(nome: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join(nome), dir.join("../../ferramentas").join(nome), dir.join("../../ferramentas/ffmpeg-shared/bin").join(nome)]
        .into_iter()
        .find(|p| p.exists())
}
