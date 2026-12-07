//! silli-trafego — simula um fluxo de vídeo sobre o transporte do Silli e mede de verdade.
//!
//!   silli-trafego recebe [--porta 47800] [--sem-reenvio]  (no PC alcançável — o escritório)
//!   silli-trafego envia <ip> [--max 100] [--inicial 10] [--fps 60] [--segundos 20] [--perda 0]
//!                            [--rajada 1] [--ritmo 3] [--chave cheia]
//!
//! Quem envia é quem "seria o PC acessado" (a casa, atrás do CGNAT): ele liga e manda os quadros.
//! `--perda N` descarta N% dos pacotes de propósito no emissor, pra ver o FEC trabalhando;
//! `--rajada R` faz cada descarte levar R pacotes seguidos (perda em rajada, que o FEC não cobre).
//! `--sem-reenvio` no receptor desliga o pedido de reenvio (NACK), pra comparar.

use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::receptor::{EventoRx, Receptor, SessaoRx};
use silli_transporte::relogio::{agora_us, percentil, timer_fino};
use socket2::{Domain, Protocol, Socket, Type};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::process::ExitCode;
use std::time::Duration;

const PORTA: u16 = 47800;

fn main() -> ExitCode {
    timer_fino();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("recebe") => recebe(&args[1..]),
        Some("envia") => envia(&args[1..]),
        _ => {
            eprintln!(
                "silli-trafego — fluxo de vídeo simulado sobre o transporte do Silli\n\n  \
                 silli-trafego recebe [--porta 47800] [--sem-reenvio]\n  \
                 silli-trafego envia <ip> [--max 100] [--inicial 10] [--fps 60] [--segundos 20] [--perda 0] [--rajada 1] [--ritmo 3] [--chave cheia]"
            );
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

fn opcao<'a>(args: &'a [String], nome: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == nome)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn num<T: std::str::FromStr>(args: &[String], nome: &str, padrao: T) -> io::Result<T> {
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

fn abre(local: SocketAddr, rcv: usize, snd: usize) -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::for_address(local), Type::DGRAM, Some(Protocol::UDP))?;
    let _ = s.set_recv_buffer_size(rcv);
    let _ = s.set_send_buffer_size(snd);
    s.bind(&local.into())?;
    Ok(s.into())
}

fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

// ---------------------------------------------------------------- envia

fn envia(args: &[String]) -> io::Result<()> {
    let alvo_txt = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "faltou o IP"))?;
    let alvo: SocketAddr = match alvo_txt.parse() {
        Ok(a) => a,
        Err(_) => (alvo_txt.as_str(), PORTA)
            .to_socket_addrs()?
            .find(|a| a.is_ipv4())
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "IP inválido"))?,
    };
    let max: f64 = num(args, "--max", 100.0)?;
    let inicial: f64 = num(args, "--inicial", 10.0)?;
    let fps: f64 = num::<f64>(args, "--fps", 60.0)?.clamp(1.0, 240.0);
    let segundos: f64 = num(args, "--segundos", 20.0)?;
    let perda_sim: f64 = num::<f64>(args, "--perda", 0.0)? / 100.0;
    let perda_rajada: u32 = num::<u32>(args, "--rajada", 1)?.max(1);
    let ritmo: f64 = num::<f64>(args, "--ritmo", 3.0)?.clamp(1.0, 10.0);
    let chave_cheia = opcao(args, "--chave") == Some("cheia");

    let sock = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
    let cfg = ConfigEmissor {
        inicial_bps: inicial * 1e6,
        min_bps: 1e6,
        max_bps: max * 1e6,
        ritmo,
        perda_sim,
        perda_rajada,
        pular_acima_ms: Some(50.0),
    };
    let mut em = Emissor::conecta(sock, alvo, cfg)
        .map_err(|e| io::Error::new(e.kind(), format!("{e} (está com `silli-trafego recebe`?)")))?;

    println!("silli-trafego → {alvo} · {fps:.0} quadros/s · começa em {inicial:.0} Mbps, teto {max:.0} Mbps · {segundos:.0} s");
    println!(
        "  ritmo {ritmo:.1}× · quadro-chave {}",
        if chave_cheia {
            "cheio (4× a cada 2 s)"
        } else {
            "diluído (intra-refresh)"
        }
    );
    if perda_sim > 0.0 {
        println!(
            "  (descartando de propósito: {:.1}% de chance por pacote, {perda_rajada} pacote(s) por vez)",
            perda_sim * 100.0
        );
    }
    println!(
        "  {:>4} {:>8} {:>8} {:>5} {:>7} {:>7} {:>7} {:>7}",
        "t", "alvo", "saiu", "fec", "perda", "fila", "rtt", "estado"
    );

    let mut sorteio: u64 = em.sessao as u64 * 0x2545_F491_4F6C_DD1D | 1;
    let mut aleat = move || {
        sorteio ^= sorteio << 13;
        sorteio ^= sorteio >> 7;
        sorteio ^= sorteio << 17;
        (sorteio >> 11) as f64 / (1u64 << 53) as f64
    };
    let intervalo = (1e6 / fps) as u64;
    let inicio = agora_us();
    let fim = inicio + (segundos * 1e6) as u64;
    let mut prox_quadro = inicio;
    let mut prox_print = inicio + 1_000_000;
    let mut numero: u32 = 0;
    let mut bytes_antes = 0u64;
    let mut rtts_todos: Vec<u64> = Vec::new();
    let mut alvos: Vec<f64> = Vec::new();

    loop {
        let t = agora_us();
        if t >= fim {
            break;
        }
        if t >= prox_quadro {
            prox_quadro += intervalo;
            if prox_quadro < t {
                prox_quadro = t + intervalo;
            }
            let media = em.ctl.alvo_bps / fps / 8.0 / (1.0 + em.ctl.fec);
            let chave = chave_cheia && numero % (fps as u32 * 2) == 0;
            let tam = if chave {
                media * 4.0
            } else {
                media * (0.75 + 0.3 * aleat())
            };
            let quadro = vec![(numero & 0xFF) as u8; (tam as usize).max(200)];
            em.envia_quadro(&quadro, t);
            numero += 1;
        }
        em.bombeia()?;

        if t >= prox_print {
            prox_print += 1_000_000;
            em.rtts.sort_unstable();
            let r = em.ultimo_retorno.unwrap_or_default();
            println!(
                "  {:>3}s {:>6.1}Mb {:>6.1}Mb {:>4.0}% {:>6.2}% {:>5}ms {:>5}ms {:>7}",
                (t - inicio) / 1_000_000,
                em.ctl.alvo_bps / 1e6,
                (em.bytes_enviados - bytes_antes) as f64 * 8.0 / 1e6,
                em.ctl.fec * 100.0,
                r.perda() * 100.0,
                ms(r.fila_us as u64),
                ms(percentil(&em.rtts, 0.5)),
                em.ctl.estado.nome()
            );
            alvos.push(em.ctl.alvo_bps / 1e6);
            bytes_antes = em.bytes_enviados;
            rtts_todos.append(&mut em.rtts);
        }

        let proximo = em.folga_us().min(prox_quadro.saturating_sub(agora_us()));
        if proximo > 2000 {
            std::thread::sleep(Duration::from_millis(1));
        } else {
            std::hint::spin_loop();
        }
    }

    rtts_todos.append(&mut em.rtts);
    rtts_todos.sort_unstable();
    let r = em.ultimo_retorno.unwrap_or_default();
    let media_alvo = if alvos.is_empty() {
        0.0
    } else {
        alvos.iter().sum::<f64>() / alvos.len() as f64
    };
    println!("\nRESUMO (emissor)");
    println!(
        "  quadros gerados {} · pulados por fila local {} · alvo médio {media_alvo:.1} Mbps",
        em.quadros_enviados, em.quadros_pulados
    );
    println!(
        "  pedidos de reenvio recebidos {} · pedaços reenviados {} · pedidos de quadro já esquecido {}",
        em.nacks_recebidos, em.pedacos_reenviados, em.pedidos_vencidos
    );
    println!(
        "  RTT mediana {} ms · p95 {} ms",
        ms(percentil(&rtts_todos, 0.5)),
        ms(percentil(&rtts_todos, 0.95))
    );
    println!("  o receptor montou {} quadros · {} só graças ao FEC · {} perdidos (veja o resumo do outro lado)", r.quadros_ok, r.recuperados, r.perdidos);
    Ok(())
}

// ---------------------------------------------------------------- recebe

fn resumo(s: &mut SessaoRx, atrasos: &mut [u64]) {
    let dur = (s.ultimo_pacote - s.inicio) as f64 / 1e6;
    atrasos.sort_unstable();
    let total = s.ok + s.perdidos;
    println!("\nRESUMO (receptor) · sessão {:08x} de {}", s.id, s.par);
    println!(
        "  {:.0} s · {:.1} Mbps em média · {} quadros montados ({:.1}/s)",
        dur,
        s.bytes_total as f64 * 8.0 / 1e6 / dur.max(0.001),
        s.ok,
        s.ok as f64 / dur.max(0.001)
    );
    println!(
        "  salvos pelo FEC {} ({:.2}%) · perdidos {} ({:.2}%) · pedaços tardios {} · reparo que sobrou {}",
        s.recuperados,
        s.recuperados as f64 * 100.0 / total.max(1) as f64,
        s.perdidos,
        s.perdidos as f64 * 100.0 / total.max(1) as f64,
        s.mont.tardios,
        s.mont.sobras
    );
    println!(
        "  reenvio: {} quadros salvos · {} pedaços pedidos · {} chegaram · ida e volta {} ms{}",
        s.mont.salvos_por_reenvio,
        s.mont.pedacos_pedidos,
        s.mont.reenvios_recebidos,
        ms(s.mont.rtt_us),
        if s.mont.pede_reenvio {
            ""
        } else {
            " (desligado)"
        }
    );
    println!(
        "  atraso do quadro além do mínimo: p50 {} · p95 {} · p99 {} · máx {} ms",
        ms(percentil(atrasos, 0.5)),
        ms(percentil(atrasos, 0.95)),
        ms(percentil(atrasos, 0.99)),
        ms(*atrasos.last().unwrap_or(&0))
    );
    println!("  (\"atraso do quadro\" = do quadro criado lá até o último pedaço chegar aqui, menos o melhor caso)");
}

fn recebe(args: &[String]) -> io::Result<()> {
    let porta: u16 = num(args, "--porta", PORTA)?;
    let sock = abre(SocketAddr::from(([0, 0, 0, 0], porta)), 8 << 20, 1 << 20)?;
    let mut rx = Receptor::new(sock);
    // Ferramenta de medida, sem aperto de mão: o vídeo de teste vem aberto.
    rx.permite_video_sem_cifra(true);
    rx.pede_reenvio = !args.iter().any(|a| a == "--sem-reenvio");
    println!(
        "silli-trafego recebendo em UDP {porta} (Ctrl+C pra sair){}",
        if rx.pede_reenvio {
            ""
        } else {
            " · sem pedir reenvio"
        }
    );
    let mut prox_print = u64::MAX;
    let (mut seg_ok, mut seg_rec_antes, mut seg_perd) = (0u32, 0u32, 0u32);
    let mut atrasos_sessao: Vec<u64> = Vec::new();

    loop {
        for ev in rx.passo(Duration::from_millis(5))? {
            match ev {
                EventoRx::NovaSessao(de, id) => {
                    println!("\n[{de}] nova sessão {id:08x}");
                    println!(
                        "  {:>4} {:>8} {:>8} {:>6} {:>6} {:>8} {:>13}",
                        "t", "chegando", "quadros", "fec", "perd", "fila", "atraso p50/p95"
                    );
                    prox_print = agora_us() + 1_000_000;
                    (seg_ok, seg_rec_antes, seg_perd) = (0, 0, 0);
                    atrasos_sessao.clear();
                }
                EventoRx::Quadro(_) => seg_ok += 1,
                EventoRx::Perdidos(n) => seg_perd += n,
                EventoRx::Outro(_) | EventoRx::Externo(..) => {}
                EventoRx::FimSessao(mut s) => {
                    atrasos_sessao.append(&mut s.atrasos);
                    resumo(&mut s, &mut atrasos_sessao);
                    println!("\naguardando nova sessão…");
                    prox_print = u64::MAX;
                }
            }
        }
        let agora = agora_us();
        if agora >= prox_print {
            if let Some(s) = rx.sessao.as_mut() {
                prox_print += 1_000_000;
                s.filas.sort_unstable();
                s.atrasos.sort_unstable();
                println!(
                    "  {:>3}s {:>6.1}Mb {:>6}/s {:>6} {:>6} {:>6}ms {:>6}/{:<6}",
                    (agora - s.inicio) / 1_000_000,
                    s.bytes_janela as f64 * 8.0 / 1e6,
                    seg_ok,
                    s.recuperados - seg_rec_antes,
                    seg_perd,
                    ms(percentil(&s.filas, 0.5)),
                    ms(percentil(&s.atrasos, 0.5)),
                    ms(percentil(&s.atrasos, 0.95))
                );
                seg_rec_antes = s.recuperados;
                s.bytes_janela = 0;
                s.filas.clear();
                atrasos_sessao.append(&mut s.atrasos);
                (seg_ok, seg_perd) = (0, 0);
            }
        }
    }
}
