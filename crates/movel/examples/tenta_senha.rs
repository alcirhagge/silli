//! Uma tentativa de senha contra um PC real, com os bytes exatos (sem digitação):
//!   tenta_senha <código> <senha>
//! Para assim que o PC responde. Se aceitar, encerra a sessão na hora.

use silli_movel::motor::{Fase, Motivo, Motor, Pedido};
use silli_movel::redes::SubRedes;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let codigo: u32 = a[0].replace(' ', "").parse().expect("código");
    let senha = a[1].clone();
    println!("senha: {} bytes {:?}", senha.len(), senha.as_bytes());
    let m = Motor::conecta(Pedido {
        codigo,
        senha,
        nome: "teste do Alcir".into(),
        pontos: vec!["187.77.224.189:47900".into()],
        redes: SubRedes::default(),
    })
    .unwrap();
    let inicio = Instant::now();
    loop {
        let e = m.estado();
        if e.fase == Fase::Conectado {
            println!(
                "ACEITOU em {:.1} s por {} — encerrando já",
                inicio.elapsed().as_secs_f64(),
                e.caminho
            );
            m.encerra();
            std::thread::sleep(Duration::from_millis(500));
            return;
        }
        if e.fase == Fase::Fim {
            println!(
                "fim em {:.1} s: {:?} · {}",
                inicio.elapsed().as_secs_f64(),
                e.motivo,
                e.aviso
            );
            if e.motivo == Motivo::SenhaErrada {
                println!("(o PC conferiu e recusou a senha)");
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
