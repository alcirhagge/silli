//! PC simulado para o emulador Android (que enxerga este computador como 10.0.2.2).
//! Uso: pc_simulado <video.h264 com AUD> <largura> <altura> [porta do ponto] [antigo]
//! "antigo" = como o Build 18, que não troca a qualidade.
//! Código 123 456 789, senha "teste-silli". Mostra na saída os toques e teclas recebidos.
//! Som: manda um tom de 440 Hz quando o celular liga o som. Texto copiado: ligado; mostra o que
//! chega do celular e, se aparecer o arquivo `copia-no-pc.txt` na pasta atual, "copia" o conteúdo
//! dele no PC (e apaga o arquivo).
use silli_movel::simulador::{Opcoes, Simulador, Video};

/// Separa o Annex B em quadros pelo delimitador (NAL 9); com NAL 5 é quadro-chave.
fn separa(b: &[u8]) -> Video {
    let mut nals = Vec::new();
    let mut i = 0;
    while i + 4 < b.len() {
        if b[i..i + 3] == [0, 0, 1] {
            let ini = if i > 0 && b[i - 1] == 0 { i - 1 } else { i };
            nals.push((ini, b[i + 3] & 0x1F));
            i += 3;
        }
        i += 1;
    }
    let mut v: Video = Vec::new();
    for (n, &(ini, tipo)) in nals.iter().enumerate() {
        let fim = nals.get(n + 1).map_or(b.len(), |x| x.0);
        if tipo == 9 || v.is_empty() {
            v.push((false, Vec::new()));
        }
        let q = v.last_mut().unwrap();
        q.0 |= tipo == 5;
        q.1.extend_from_slice(&b[ini..fim]);
    }
    v
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let video = separa(&std::fs::read(&a[0]).expect("vídeo"));
    println!(
        "{} quadros, {} quadros-chave",
        video.len(),
        video.iter().filter(|q| q.0).count()
    );
    let sim = Simulador::sobe(Opcoes {
        senha: "teste-silli".into(),
        porta_ponto: a.get(3).map_or(47950, |p| p.parse().expect("porta")),
        anuncia: std::net::Ipv4Addr::new(10, 0, 2, 2),
        largura: a[1].parse().expect("largura"),
        altura: a[2].parse().expect("altura"),
        video,
        pc_antigo: a.get(4).is_some_and(|x| x == "antigo"),
        texto: true,
        mostra: true,
        ..Opcoes::default()
    });
    println!("ponto simulado em {}", sim.ponto);
    let (mut visto, mut som) = (None, 0);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let t = sim.texto_do_celular();
        if t != visto {
            println!("texto copiado no celular: {t:?}");
            visto = t;
        }
        let n = sim.pacotes_de_som();
        if n / 100 != som / 100 {
            println!("som: {n} pacotes mandados");
        }
        som = n;
        if let Ok(t) = std::fs::read_to_string("copia-no-pc.txt") {
            let _ = std::fs::remove_file("copia-no-pc.txt");
            println!("copiado no PC: {t:?}");
            sim.copia_no_pc(&t);
        }
    }
}
