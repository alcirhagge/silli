//! Prova do caminho reserva num ponto de encontro de verdade.
//!
//!   prova_reserva <ip:porta do ponto> [segundos] [Mbps]
//!     Sobe um PC simulado (código sorteado) que só fala com o ponto e o acessa com o motor do app.
//!
//!   prova_reserva <ip:porta do ponto> --pc <código>
//!     Confere se um Silli de verdade chega pelo ponto: espera o desafio de autenticação e para.
//!     Não manda senha nem pedido de acesso e ignora qualquer caminho direto.
//!
//!   prova_reserva <ip:porta do ponto> --calado
//!     PC simulado que se registra mas não atende a chamada: o ponto tem que avisar o celular, e
//!     a mensagem final tem que mandar conferir o PC (não a rede).

use silli_movel::motor::{Fase, Motor, Pedido};
use silli_movel::redes::SubRedes;
use silli_movel::simulador::{Opcoes, Simulador};
use silli_movel::{aperto, config::aleatorio};
use silli_ponto::Msg;
use silli_transporte::pacote::{le_ola, ola, OLA, OLA_RESP};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let ponto: SocketAddr = a[0].parse().expect("ip:porta do ponto");
    if a.get(1).is_some_and(|x| x == "--calado") {
        return pc_calado(ponto);
    }
    if a.get(1).is_some_and(|x| x == "--pc") {
        return pc_de_verdade(ponto, silli_ponto::le_codigo(&a[2]).expect("código"));
    }
    let segundos: u64 = a.get(1).map_or(15, |x| x.parse().expect("segundos"));
    let mbps: f64 = a.get(2).map_or(20.0, |x| x.parse().expect("Mbps"));
    let codigo = 100_000_000 + u32::from_le_bytes(aleatorio()) % 900_000_000;
    let senha = format!("{:08x}", u32::from_le_bytes(aleatorio()));
    // 30 quadros por segundo.
    let tamanho = (mbps * 1e6 / 8.0 / 30.0) as usize;
    let sim = Simulador::registrado(
        Opcoes {
            codigo,
            senha: senha.clone(),
            video: (0..30).map(|i| (i == 0, vec![i; tamanho])).collect(),
            ..Opcoes::default()
        },
        ponto,
        true,
    )
    .expect("registro no ponto");
    let inicio = Instant::now();
    let m = Motor::conecta(Pedido {
        codigo,
        senha,
        nome: "prova do caminho reserva".into(),
        pontos: vec![ponto.to_string()],
        redes: SubRedes::default(),
    })
    .unwrap();
    while m.estado().fase != Fase::Conectado {
        let e = m.estado();
        assert!(e.fase != Fase::Fim, "não conectou: {}", e.aviso);
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "conectou em {:.1} s por {}",
        inicio.elapsed().as_secs_f64(),
        m.estado().caminho
    );
    let (inicio, mut quadros, mut medida) = (Instant::now(), 0u32, Instant::now());
    while inicio.elapsed() < Duration::from_secs(segundos) {
        match m.quadro(Duration::from_millis(200)) {
            Ok(q) => quadros += q.is_some() as u32,
            Err(()) => panic!("caiu: {}", m.estado().aviso),
        }
        if medida.elapsed() >= Duration::from_secs(5) {
            medida = Instant::now();
            let e = m.estado();
            println!(
                "{} quadros/s, {:.1} Mbps, atraso {:.0} ms, {} perdidos no total, fila de envio {} KB",
                e.qps,
                e.mbps,
                e.atraso_ms,
                e.perdidos,
                sim.fila_de_envio() / 1000
            );
        }
    }
    println!(
        "{quadros} quadros entregues de {} enviados; {} perdidos",
        sim.quadros_enviados(),
        m.estado().perdidos
    );
    m.encerra();
    std::thread::sleep(Duration::from_millis(600));
    println!("{}", m.estado().aviso);
}

fn pc_de_verdade(ponto: SocketAddr, codigo: u32) {
    let sock = UdpSocket::bind("0.0.0.0:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let pedido = u32::from_le_bytes(aleatorio());
    let procura = Msg::Procura {
        codigo,
        pedido,
        locais: vec![],
    };
    sock.send_to(&procura.bytes(), ponto).unwrap();
    let (inicio, mut chave_pc, mut buf) = (Instant::now(), None, [0u8; 2048]);
    while inicio.elapsed() < Duration::from_secs(10) {
        let Ok((n, de)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if de != ponto {
            continue;
        }
        let b = &buf[..n];
        let t = inicio.elapsed().as_secs_f64();
        if let Some(Msg::Encontrado {
            situacao,
            chave,
            candidatos,
            ..
        }) = Msg::le(b)
        {
            let oferecido = candidatos.iter().any(|c| SocketAddr::V4(*c) == ponto);
            println!("{t:.1} s: situação {situacao}; caminho reserva oferecido: {oferecido}");
            chave_pc = Some(chave);
        } else if let Some((OLA, id)) = le_ola(b) {
            sock.send_to(&ola(OLA_RESP, id), ponto).unwrap();
        } else if let Some(d) = aperto::le_desafio(b) {
            // Só confere a assinatura: a resposta é calculada aqui e nunca é enviada.
            let confere = aperto::responde(&d, chave_pc, codigo, "", "prova").is_ok();
            println!("{t:.1} s: desafio recebido pelo ponto; identidade do PC confere: {confere}");
            return;
        }
    }
    println!("o desafio não chegou pelo ponto");
    std::process::exit(1);
}

fn pc_calado(ponto: SocketAddr) {
    let codigo = 100_000_000 + u32::from_le_bytes(aleatorio()) % 900_000_000;
    let op = Opcoes {
        codigo,
        calado: true,
        ..Opcoes::default()
    };
    let _sim = Simulador::registrado(op, ponto, true).expect("registro no ponto");
    let inicio = Instant::now();
    let m = Motor::conecta(Pedido {
        codigo,
        senha: "abcd-efgh".into(),
        nome: "prova do PC calado".into(),
        pontos: vec![ponto.to_string()],
        redes: SubRedes::default(),
    })
    .unwrap();
    let mut visto = String::new();
    while m.estado().fase != Fase::Fim {
        let aviso = m.estado().aviso;
        if aviso != visto {
            println!("{:5.1} s  {aviso}", inicio.elapsed().as_secs_f64());
            visto = aviso;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let fim = m.estado().aviso;
    println!("{:5.1} s  FIM: {fim}", inicio.elapsed().as_secs_f64());
    assert_eq!(fim, silli_movel::motor::falha_ao_abrir(false, true));
    println!("ok: o ponto avisou que o PC não respondeu");
}
