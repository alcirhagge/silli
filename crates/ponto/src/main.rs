//! silli-ponto — servidor do ponto de encontro. Leve: só registros "código → endereços".
//!
//!   silli-ponto [--porta 47900]

use silli_ponto::*;
use std::collections::HashMap;
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

/// Registro some se o PC não renovar nesse tempo (ele renova a cada 5 s — o NAT da rede esquece o
/// caminho em menos de ~12 s, então um registro velho aponta pra um buraco já fechado).
const VALIDADE: Duration = Duration::from_secs(20);
/// Proteção contra varrer códigos: no máximo isso de PROCURAs por IP por minuto.
const PROCURAS_POR_MINUTO: u32 = 30;

struct Registro {
    dono: [u8; 16],
    chave: [u8; 32],
    publico: SocketAddrV4,
    locais: Vec<SocketAddrV4>,
    visto: Instant,
}

fn agora() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}:{:02}Z", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let porta: u16 = args
        .iter()
        .position(|a| a == "--porta")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORTA_PADRAO);
    let sock = UdpSocket::bind(("0.0.0.0", porta))?;
    sock.set_read_timeout(Some(Duration::from_secs(5)))?;
    println!("{} silli-ponto ouvindo UDP {porta}", agora());

    let mut regs: HashMap<u32, Registro> = HashMap::new();
    let mut procuras: HashMap<std::net::Ipv4Addr, (Instant, u32)> = HashMap::new();
    let mut ultima_limpeza = Instant::now();
    let mut buf = [0u8; 1500];

    loop {
        if ultima_limpeza.elapsed() > Duration::from_secs(30) {
            let antes = regs.len();
            regs.retain(|_, r| r.visto.elapsed() < VALIDADE);
            procuras.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(60));
            if regs.len() != antes {
                println!("{} limpeza: {} PCs ativos", agora(), regs.len());
            }
            ultima_limpeza = Instant::now();
        }
        let (n, de) = match sock.recv_from(&mut buf) {
            Ok(x) => x,
            Err(_) => continue,
        };
        let (Some(de4), Some(msg)) = (v4(de), Msg::le(&buf[..n])) else {
            continue;
        };

        match msg {
            Msg::Registra {
                codigo,
                dono,
                chave,
                locais,
            } => {
                let situacao = match regs.get(&codigo) {
                    Some(r) if r.dono != dono && r.visto.elapsed() < VALIDADE => EM_USO,
                    _ => OK,
                };
                if situacao == OK {
                    let novo = regs
                        .get(&codigo)
                        .is_none_or(|r| r.publico != de4 || r.visto.elapsed() > VALIDADE);
                    regs.insert(
                        codigo,
                        Registro {
                            dono,
                            chave,
                            publico: de4,
                            locais,
                            visto: Instant::now(),
                        },
                    );
                    if novo {
                        println!(
                            "{} {} registrado de {de4} ({} PCs ativos)",
                            agora(),
                            formata_codigo(codigo),
                            regs.len()
                        );
                    }
                }
                let _ = sock.send_to(
                    &Msg::Registrado {
                        situacao,
                        publico: de4,
                    }
                    .bytes(),
                    de,
                );
            }
            Msg::Procura {
                codigo,
                pedido,
                locais,
            } => {
                let e = procuras.entry(*de4.ip()).or_insert((Instant::now(), 0));
                if e.0.elapsed() > Duration::from_secs(60) {
                    *e = (Instant::now(), 0);
                }
                e.1 += 1;
                if e.1 > PROCURAS_POR_MINUTO {
                    let _ = sock.send_to(
                        &Msg::Encontrado {
                            pedido,
                            situacao: LIMITE,
                            chave: [0; 32],
                            candidatos: vec![],
                        }
                        .bytes(),
                        de,
                    );
                    continue;
                }
                match regs.get(&codigo).filter(|r| r.visto.elapsed() < VALIDADE) {
                    Some(r) => {
                        // Locais primeiro: o caminho pela rede interna é o preferido.
                        let mut cand_pc = r.locais.clone();
                        cand_pc.push(r.publico);
                        let mut cand_quem_ve = locais;
                        cand_quem_ve.push(de4);
                        let _ = sock.send_to(
                            &Msg::Encontrado {
                                pedido,
                                situacao: OK,
                                chave: r.chave,
                                candidatos: cand_pc,
                            }
                            .bytes(),
                            de,
                        );
                        let chamada = Msg::Chamada {
                            codigo,
                            pedido,
                            candidatos: cand_quem_ve,
                        }
                        .bytes();
                        let destino = SocketAddr::V4(r.publico);
                        for _ in 0..3 {
                            let _ = sock.send_to(&chamada, destino);
                        }
                        println!(
                            "{} {de4} procurou {} → chamando {} (registro de {:.0} s atrás)",
                            agora(),
                            formata_codigo(codigo),
                            r.publico,
                            r.visto.elapsed().as_secs_f32()
                        );
                    }
                    None => {
                        let _ = sock.send_to(
                            &Msg::Encontrado {
                                pedido,
                                situacao: NAO_ENCONTRADO,
                                chave: [0; 32],
                                candidatos: vec![],
                            }
                            .bytes(),
                            de,
                        );
                        println!(
                            "{} {de4} procurou {} → não está ligado",
                            agora(),
                            formata_codigo(codigo)
                        );
                    }
                }
            }
            _ => {}
        }
    }
}
