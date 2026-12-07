//! Ponta a ponta por UDP local: emissor e receptor de verdade, perda em RAJADA simulada no emissor
//! (o FEC sozinho não cobre), com e sem pedido de reenvio (NACK). Confere os bytes de cada quadro.

use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::receptor::{EventoRx, Receptor};
use silli_transporte::relogio::timer_fino;
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const QUADROS: u32 = 240;
const TAM: usize = 30_000; // 27 originais + 2 de reparo (FEC mínimo de 5%)

fn conteudo(n: u32) -> Vec<u8> {
    (0..TAM)
        .map(|i| (i as u32).wrapping_mul(2654435761) as u8 ^ n as u8)
        .collect()
}

/// Igual aos apps: buffers de 8 MB (o padrão do Windows, 64 KB, transborda numa rajada).
fn abre() -> UdpSocket {
    let local: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).unwrap();
    s.set_recv_buffer_size(8 << 20).unwrap();
    s.set_send_buffer_size(8 << 20).unwrap();
    s.bind(&local.into()).unwrap();
    s.into()
}

struct Resultado {
    entregues: u32,
    perdidos: u32,
    corrompidos: u32,
    salvos: u64,
    reenviados: u64,
}

fn rodada(pede_reenvio: bool, perda: f64) -> Resultado {
    timer_fino();
    let sock_rx = abre();
    let alvo = sock_rx.local_addr().unwrap();
    let recebe = std::thread::spawn(move || {
        let mut rx = Receptor::new(sock_rx);
        rx.permite_video_sem_cifra(true);
        rx.pede_reenvio = pede_reenvio;
        rx.silencio_us = 400_000;
        let (mut entregues, mut perdidos, mut corrompidos) = (0, 0, 0);
        let inicio = Instant::now();
        while inicio.elapsed() < Duration::from_secs(20) {
            for e in rx.passo(Duration::from_millis(1)).unwrap() {
                match e {
                    EventoRx::Quadro(q) => {
                        entregues += 1;
                        if q.dados != conteudo(q.numero) {
                            corrompidos += 1;
                        }
                    }
                    EventoRx::Perdidos(n) => perdidos += n,
                    EventoRx::FimSessao(s) => {
                        let salvos = s.mont.salvos_por_reenvio;
                        // Sem NACK, cada quadro incompleto segura a fila pelo prazo: os últimos
                        // podem nem ser declarados perdidos antes de a sessão acabar. Conta tudo
                        // que não chegou.
                        perdidos = perdidos.max(QUADROS - entregues);
                        return (entregues, perdidos, corrompidos, salvos);
                    }
                    _ => {}
                }
            }
        }
        panic!("a sessão não terminou");
    });

    let sock_tx = abre();
    let cfg = ConfigEmissor {
        inicial_bps: 60e6,
        min_bps: 40e6,
        max_bps: 100e6,
        ritmo: 3.0,
        perda_sim: perda,
        perda_rajada: 6,
        pular_acima_ms: None,
    };
    let mut em = Emissor::conecta(sock_tx, alvo, cfg).unwrap();
    let passo = Duration::from_micros(8_333);
    let inicio = Instant::now();
    for n in 0..QUADROS {
        em.envia_quadro(&conteudo(n), silli_transporte::relogio::agora_us());
        let ate = inicio + passo * (n + 1);
        while Instant::now() < ate {
            em.bombeia().unwrap();
            std::thread::yield_now();
        }
    }
    // Continua atendendo pedidos atrasados antes de calar.
    let fim = Instant::now() + Duration::from_millis(300);
    while Instant::now() < fim {
        em.bombeia().unwrap();
        std::thread::yield_now();
    }
    let reenviados = em.pedacos_reenviados;
    drop(em);
    let (entregues, perdidos, corrompidos, salvos) = recebe.join().unwrap();
    Resultado {
        entregues,
        perdidos,
        corrompidos,
        salvos,
        reenviados,
    }
}

/// Só em release, como o app: sem otimização, montar e reparar cada quadro fica tão lento que a
/// própria bancada atrasa os pedidos (medido em 07/12/2026: ~25 ms por quadro no mesmo PC).
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "medir em release: cargo test --release -p silli-transporte --test reenvio"
)]
fn rajada_sem_reenvio_perde_e_com_reenvio_chega_tudo() {
    let limpa = rodada(false, 0.0);
    assert_eq!(
        (limpa.entregues, limpa.perdidos),
        (QUADROS, 0),
        "sem perda simulada a bancada não pode perder nada"
    );
    let sem = rodada(false, 0.006);
    let com = rodada(true, 0.006);
    eprintln!(
        "sem NACK: {} entregues, {} perdidos · com NACK: {} entregues, {} perdidos, {} salvos, {} pedaços reenviados",
        sem.entregues, sem.perdidos, com.entregues, com.perdidos, com.salvos, com.reenviados
    );
    assert_eq!(sem.corrompidos + com.corrompidos, 0);
    assert_eq!(sem.reenviados, 0, "desligado no receptor, ninguém pede");
    assert!(
        sem.perdidos >= 5,
        "a perda simulada precisa derrubar quadros sem NACK"
    );
    assert_eq!(com.perdidos, 0);
    assert_eq!(com.entregues, QUADROS);
    assert!(com.salvos >= 5 && com.reenviados > 0);
}
