//! silli-sonda — mede o caminho de rede entre dois PCs, por UDP direto, sem servidor no meio.
//!
//!   silli-sonda escuta [--porta 47800]
//!   silli-sonda liga <ip>[:porta] [--taxas 20,50,100] [--segundos 5] [--pings 200] [--tamanho 1200]
//!
//! Quem está atrás de CGNAT roda `liga`; quem é alcançável roda `escuta`.
//! A descida (escuta -> liga) volta pelo mesmo buraco do NAT que a subida abriu.

mod medida;
mod proto;

use medida::{agora_us, percentil, Recepcao, Resumo};
use proto::*;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const PORTA_PADRAO: u16 = 47800;
const BUFFER_SO: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("escuta") => escuta(&args[1..]),
        Some("liga") => liga(&args[1..]),
        _ => {
            eprintln!("{}", AJUDA);
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::FAILURE
        }
    }
}

const AJUDA: &str = "silli-sonda — mede latência, variação, perda e banda entre dois PCs

  silli-sonda escuta [--porta 47800]
  silli-sonda liga <ip>[:porta] [--taxas 20,50,100] [--segundos 5] [--pings 200] [--tamanho 1200]

Quem está atrás de CGNAT roda `liga`; o PC alcançável roda `escuta`.";

// ---------------------------------------------------------------- utilitários

fn opcao<'a>(args: &'a [String], nome: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == nome)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn opcao_num<T: std::str::FromStr>(args: &[String], nome: &str, padrao: T) -> io::Result<T> {
    match opcao(args, nome) {
        None => Ok(padrao),
        Some(v) => v.parse().map_err(|_| {
            io::Error::new(
                ErrorKind::InvalidInput,
                format!("valor inválido em {nome}: {v}"),
            )
        }),
    }
}

fn abre_socket(local: SocketAddr) -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::for_address(local), Type::DGRAM, Some(Protocol::UDP))?;
    // Buffer grande: sem isso o próprio Windows descarta pacote em rajada e a "perda" seria do medidor.
    let _ = s.set_recv_buffer_size(BUFFER_SO);
    let _ = s.set_send_buffer_size(BUFFER_SO);
    s.bind(&local.into())?;
    Ok(s.into())
}

/// Erros que o Windows devolve no UDP e que não significam nada pra nós
/// (ex.: WSAECONNRESET quando chega um ICMP "porta inalcançável" de um envio anterior).
fn erro_ignoravel(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::ConnectionReset
            | ErrorKind::WouldBlock
            | ErrorKind::TimedOut
            | ErrorKind::Interrupted
    )
}

/// Envia uma rajada ritmada. Devolve quantos pacotes saíram.
fn envia_rajada(
    sock: &UdpSocket,
    para: SocketAddr,
    tipo: u8,
    sessao: u32,
    mbps: f64,
    duracao: Duration,
    tamanho: usize,
) -> u32 {
    let pps = mbps * 1_000_000.0 / 8.0 / tamanho as f64;
    let mut buf = vec![0xA5u8; tamanho];
    let inicio = Instant::now();
    let mut seq: u32 = 0;
    loop {
        let decorrido = inicio.elapsed();
        if decorrido >= duracao {
            break;
        }
        let devidos = (decorrido.as_secs_f64() * pps) as u32 + 1;
        while seq < devidos {
            escreve(
                &mut buf,
                Cab {
                    tipo,
                    sessao,
                    seq,
                    ts: agora_us(),
                },
            );
            let _ = sock.send_to(&buf, para);
            seq += 1;
        }
        // O sleep do Windows tem grão de ~1-15 ms: dorme só quando sobra folga, senão gira.
        let proximo = Duration::from_secs_f64(seq as f64 / pps);
        let falta = proximo.saturating_sub(inicio.elapsed());
        if falta > Duration::from_millis(3) {
            std::thread::sleep(falta - Duration::from_millis(2));
        } else {
            std::hint::spin_loop();
        }
    }
    seq
}

fn ms(us: u64) -> String {
    format!("{:.2}", us as f64 / 1000.0)
}

// ---------------------------------------------------------------- escuta

fn escuta(args: &[String]) -> io::Result<()> {
    let porta: u16 = opcao_num(args, "--porta", PORTA_PADRAO)?;
    let sock = abre_socket(SocketAddr::from(([0, 0, 0, 0], porta)))?;
    println!("silli-sonda escutando UDP {porta} (Ctrl+C pra sair)");

    let mut subidas: HashMap<(SocketAddr, u32), Recepcao> = HashMap::new();
    let mut relatadas: HashSet<(SocketAddr, u32)> = HashSet::new();
    let mut descidas: HashSet<(SocketAddr, u32)> = HashSet::new();
    let mut pings: HashMap<SocketAddr, u32> = HashMap::new();
    let mut buf = vec![0u8; 65536];

    loop {
        let (n, de) = match sock.recv_from(&mut buf) {
            Ok(x) => x,
            Err(e) if erro_ignoravel(&e) => continue,
            Err(e) => {
                eprintln!("aviso: recv: {e}");
                continue;
            }
        };
        let chegada = agora_us();
        let Some(c) = le(&buf[..n]) else { continue };

        match c.tipo {
            OLA => {
                println!("[{de}] conectou");
                let resp = pacote(
                    Cab {
                        tipo: OLA_RESP,
                        ..c
                    },
                    de.to_string().as_bytes(),
                );
                let _ = sock.send_to(&resp, de);
            }
            PING => {
                buf[3] = PONG;
                let _ = sock.send_to(&buf[..n], de);
                let p = pings.entry(de).or_insert(0);
                *p += 1;
                if *p % 100 == 0 {
                    println!("[{de}] {p} pings respondidos");
                }
            }
            DADO => subidas
                .entry((de, c.sessao))
                .or_default()
                .registra(c.seq, c.ts, chegada, n),
            PEDE_RELATORIO => {
                let r = subidas
                    .get(&(de, c.sessao))
                    .map(|s| s.resumo())
                    .unwrap_or_default();
                let resp = pacote(
                    Cab {
                        tipo: RELATORIO,
                        ..c
                    },
                    &r.bytes_le(),
                );
                let _ = sock.send_to(&resp, de);
                if relatadas.insert((de, c.sessao)) {
                    println!(
                        "[{de}] subida recebida: {} pacotes, {:.1} Mbps, fila p95 {} ms",
                        r.recebidos,
                        r.mbps(),
                        ms(r.fila_p95)
                    );
                }
            }
            PEDE_DESCIDA => {
                if !descidas.insert((de, c.sessao)) {
                    continue; // pedido repetido: a rajada já está saindo
                }
                let Some(p) = PedidoDescida::de(&buf[CAB..n]) else {
                    continue;
                };
                let tamanho = (p.tamanho as usize).clamp(CAB + 8, 1472);
                let mbps = p.kbps as f64 / 1000.0;
                let dur = Duration::from_millis(p.ms.min(60_000) as u64);
                println!(
                    "[{de}] descida pedida: {mbps:.0} Mbps por {:.0} s",
                    dur.as_secs_f64()
                );
                let s2 = sock.try_clone()?;
                let sessao = c.sessao;
                std::thread::spawn(move || {
                    let enviados = envia_rajada(&s2, de, DESCIDA, sessao, mbps, dur, tamanho);
                    let fim = pacote(
                        Cab {
                            tipo: FIM_DESCIDA,
                            sessao,
                            seq: enviados,
                            ts: agora_us(),
                        },
                        &enviados.to_le_bytes(),
                    );
                    for _ in 0..5 {
                        let _ = s2.send_to(&fim, de);
                        std::thread::sleep(Duration::from_millis(20));
                    }
                });
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- liga

fn resolve(alvo: &str) -> io::Result<SocketAddr> {
    if let Ok(a) = alvo.parse::<SocketAddr>() {
        return Ok(a);
    }
    (alvo, PORTA_PADRAO)
        .to_socket_addrs()
        .or_else(|_| alvo.to_socket_addrs())?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, format!("não resolvi {alvo}")))
}

/// Espera um pacote de `tipo` e `sessao` até o prazo. Ignora o resto.
fn espera(
    sock: &UdpSocket,
    buf: &mut [u8],
    tipo: u8,
    sessao: u32,
    prazo: Instant,
) -> Option<(Cab, usize)> {
    loop {
        let falta = prazo.saturating_duration_since(Instant::now());
        if falta.is_zero() {
            return None;
        }
        sock.set_read_timeout(Some(falta.max(Duration::from_millis(1))))
            .ok()?;
        match sock.recv_from(buf) {
            Ok((n, _)) => {
                if let Some(c) = le(&buf[..n]) {
                    if c.tipo == tipo && c.sessao == sessao {
                        return Some((c, n));
                    }
                }
            }
            Err(e) if erro_ignoravel(&e) => continue,
            Err(_) => return None,
        }
    }
}

fn liga(args: &[String]) -> io::Result<()> {
    let alvo_txt = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or_else(|| {
            io::Error::new(
                ErrorKind::InvalidInput,
                "faltou o IP: silli-sonda liga <ip>",
            )
        })?;
    let alvo = resolve(alvo_txt)?;
    let segundos: f64 = opcao_num(args, "--segundos", 5.0)?;
    let n_pings: u32 = opcao_num(args, "--pings", 200)?;
    let tamanho: usize = opcao_num::<usize>(args, "--tamanho", 1200)?.clamp(CAB + 8, 1472);
    let taxas: Vec<f64> = opcao(args, "--taxas")
        .unwrap_or("20,50,100")
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();

    let sock = abre_socket(SocketAddr::from(([0, 0, 0, 0], 0)))?;
    let mut buf = vec![0u8; 65536];
    let base = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1))
        & 0x7FFF_0000;

    // 1) Olá: prova que o caminho existe e mostra como o outro lado nos vê.
    println!("silli-sonda → {alvo}");
    let mut visto_como = None;
    for _ in 0..5 {
        let t0 = agora_us();
        let _ = sock.send_to(
            &pacote(
                Cab {
                    tipo: OLA,
                    sessao: base,
                    seq: 0,
                    ts: t0,
                },
                &[],
            ),
            alvo,
        );
        if let Some((_, n)) = espera(
            &sock,
            &mut buf,
            OLA_RESP,
            base,
            Instant::now() + Duration::from_millis(700),
        ) {
            visto_como = Some(String::from_utf8_lossy(&buf[CAB..n]).to_string());
            println!(
                "  conectou em {} ms · o outro lado te vê como {}",
                ms(agora_us() - t0),
                visto_como.as_deref().unwrap_or("?")
            );
            break;
        }
    }
    if visto_como.is_none() {
        return Err(io::Error::new(
            ErrorKind::TimedOut,
            format!("{alvo} não respondeu (o outro lado está com `silli-sonda escuta`? firewall liberado?)"),
        ));
    }

    // 2) Pings: latência de ida e volta com relógio de alta resolução.
    if n_pings > 0 {
        let sessao = base + 1;
        let mut rtts: Vec<u64> = Vec::with_capacity(n_pings as usize);
        let mut perdidos = 0u32;
        for seq in 0..n_pings {
            let t0 = agora_us();
            let mut p = vec![0u8; 64];
            escreve(
                &mut p,
                Cab {
                    tipo: PING,
                    sessao,
                    seq,
                    ts: t0,
                },
            );
            let _ = sock.send_to(&p, alvo);
            let prazo = Instant::now() + Duration::from_millis(500);
            let mut achou = false;
            while let Some((c, _)) = espera(&sock, &mut buf, PONG, sessao, prazo) {
                if c.seq == seq {
                    rtts.push(agora_us() - c.ts);
                    achou = true;
                    break;
                }
            }
            if !achou {
                perdidos += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let variacao = if rtts.len() > 1 {
            rtts.windows(2).map(|w| w[0].abs_diff(w[1])).sum::<u64>() / (rtts.len() as u64 - 1)
        } else {
            0
        };
        let mut ord = rtts.clone();
        ord.sort_unstable();
        let p = |q| percentil(&ord, q).map(ms).unwrap_or_else(|| "-".into());
        println!("\nLATÊNCIA (ida e volta, {n_pings} pings)");
        println!(
            "  mín {}  ·  mediana {}  ·  p95 {}  ·  p99 {}  ·  máx {} ms",
            p(0.0),
            p(0.5),
            p(0.95),
            p(0.99),
            p(1.0)
        );
        println!(
            "  variação média {} ms  ·  perdidos {perdidos} ({:.1}%)",
            ms(variacao),
            perdidos as f64 * 100.0 / n_pings as f64
        );
    }

    // 3) Rajadas nas duas direções.
    let dur = Duration::from_secs_f64(segundos);
    println!("\nBANDA ({segundos:.0} s por teste, pacotes de {tamanho} bytes)");
    println!(
        "  {:<9} {:>7} {:>9} {:>8} {:>7} {:>9} {:>9} {:>9}",
        "sentido", "pedido", "recebido", "perda", "ordem", "fila p50", "fila p95", "fila máx"
    );
    for (k, &mbps) in taxas.iter().enumerate() {
        let s_sub = base + 100 + k as u32 * 2;
        let s_des = s_sub + 1;

        // subida: liga -> escuta
        let enviados = envia_rajada(&sock, alvo, DADO, s_sub, mbps, dur, tamanho);
        std::thread::sleep(Duration::from_millis(300));
        let mut resumo = None;
        for _ in 0..10 {
            let _ = sock.send_to(
                &pacote(
                    Cab {
                        tipo: PEDE_RELATORIO,
                        sessao: s_sub,
                        seq: 0,
                        ts: 0,
                    },
                    &[],
                ),
                alvo,
            );
            if let Some((_, n)) = espera(
                &sock,
                &mut buf,
                RELATORIO,
                s_sub,
                Instant::now() + Duration::from_millis(300),
            ) {
                resumo = Resumo::de(&buf[CAB..n]);
                break;
            }
        }
        imprime_linha("subida ↑", mbps, enviados as u64, resumo);

        // descida: escuta -> liga (volta pelo buraco do NAT)
        let pedido = pacote(
            Cab {
                tipo: PEDE_DESCIDA,
                sessao: s_des,
                seq: 0,
                ts: 0,
            },
            &PedidoDescida {
                kbps: (mbps * 1000.0) as u32,
                ms: dur.as_millis() as u32,
                tamanho: tamanho as u16,
            }
            .bytes(),
        );
        let mut rec = Recepcao::default();
        let mut enviados_la: Option<u64> = None;
        let inicio = Instant::now();
        let limite = inicio + dur + Duration::from_secs(3);
        let mut ultimo_pedido = Instant::now() - Duration::from_secs(1);
        let mut pedidos = 0;
        let mut fim_em: Option<Instant> = None;
        while Instant::now() < limite {
            if rec.recebidos() == 0
                && pedidos < 5
                && ultimo_pedido.elapsed() > Duration::from_millis(300)
            {
                let _ = sock.send_to(&pedido, alvo);
                ultimo_pedido = Instant::now();
                pedidos += 1;
            }
            if let Some(f) = fim_em {
                if f.elapsed() > Duration::from_millis(200) {
                    break; // dá um tempinho pros atrasados depois do FIM
                }
            }
            sock.set_read_timeout(Some(Duration::from_millis(20)))?;
            match sock.recv_from(&mut buf) {
                Ok((n, _)) => {
                    let chegada = agora_us();
                    let Some(c) = le(&buf[..n]) else { continue };
                    if c.sessao != s_des {
                        continue;
                    }
                    if c.tipo == DESCIDA {
                        rec.registra(c.seq, c.ts, chegada, n);
                    } else if c.tipo == FIM_DESCIDA && n >= CAB + 4 {
                        enviados_la =
                            Some(u32::from_le_bytes(buf[CAB..CAB + 4].try_into().unwrap()) as u64);
                        fim_em.get_or_insert(Instant::now());
                    }
                }
                Err(e) if erro_ignoravel(&e) => {}
                Err(e) => return Err(e),
            }
        }
        let r = rec.resumo();
        let enviados_desc = enviados_la.unwrap_or(r.recebidos);
        imprime_linha("descida ↓", mbps, enviados_desc, Some(r));
        if enviados_la.is_none() {
            println!(
                "            (não chegou o FIM da descida: perda calculada só sobre o que chegou)"
            );
        }
    }
    println!(
        "\nfila = quanto cada pacote atrasou além do mais rápido (ms). Perto de 0 = rede folgada."
    );
    Ok(())
}

fn imprime_linha(sentido: &str, pedido: f64, enviados: u64, r: Option<Resumo>) {
    match r {
        None => println!("  {sentido:<9} {pedido:>5.0}Mb   sem relatório do outro lado"),
        Some(r) => {
            let perda = if enviados > 0 {
                enviados.saturating_sub(r.recebidos) as f64 * 100.0 / enviados as f64
            } else {
                0.0
            };
            println!(
                "  {:<9} {:>5.0}Mb {:>7.1}Mb {:>7.2}% {:>7} {:>9} {:>9} {:>9}",
                sentido,
                pedido,
                r.mbps(),
                perda,
                r.fora_de_ordem,
                ms(r.fila_p50),
                ms(r.fila_p95),
                ms(r.fila_max)
            );
        }
    }
}
