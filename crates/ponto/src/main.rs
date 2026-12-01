//! silli-ponto — servidor do ponto de encontro.
//!
//!   silli-ponto [--porta 47900] [--publico 203.0.113.7]
//!
//! `--publico` é o IPv4 deste servidor visto de fora e liga o caminho reserva (`retransmissor`).

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let opcao = |nome: &str| {
        let i = args.iter().position(|a| a == nome)?;
        Some(args.get(i + 1).map_or("", String::as_str))
    };
    let porta: u16 = opcao("--porta")
        .and_then(|p| p.parse().ok())
        .unwrap_or(silli_ponto::PORTA_PADRAO);
    let publico = opcao("--publico").map(|ip| {
        let ip: Ipv4Addr = ip.parse().expect("--publico precisa de um IPv4");
        SocketAddrV4::new(ip, porta)
    });
    silli_ponto::servidor::roda(UdpSocket::bind(("0.0.0.0", porta))?, publico)
}
