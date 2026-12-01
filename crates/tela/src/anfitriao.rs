//! O lado ACESSADO: captura a tela, comprime, manda e aplica mouse/teclado.
//! Também o "anfitrião": fica registrado no ponto de encontro e atende quem chama pelo código.

use crate::aperto::{self, Identidade};
use crate::config::Config;
use crate::registro;
use crate::entrada::{le_entrada, pacote_ack, CanalRecebe, Ev, CMD_DESCONECTAR, CMD_MONITOR};
use crate::quadro::{embala, CabQuadro};
use crate::rtp::Codec;
use crate::util::{abre, candidato_local, ms, resolve};
use crate::captura_dxgi::{self, Capturador, QuadroCapturado};
use crate::libav::{Codificador, Libav};
use crate::win;
use silli_ponto::{Msg, EM_USO, OK, PORTA_LAN};
use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::relogio::{agora_us, percentil};
use std::collections::{HashSet, VecDeque};
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct CfgCaptura {
    pub fps: u32,
    pub mbps: f64,
    pub fatias: u32,
    pub codec: Codec,
    pub encoders: Vec<&'static str>,
}

impl Default for CfgCaptura {
    fn default() -> Self {
        Self { fps: 60, mbps: 20.0, fatias: 6, codec: Codec::H264, encoders: vec!["amf", "nvenc", "qsv", "mf", "x264"] }
    }
}

fn inicia_video<'a>(lib: &'a Libav, cfg: &CfgCaptura, monitor: u32) -> io::Result<(Capturador, Codificador<'a>, QuadroCapturado, Vec<u8>, bool)> {
    let mut cap = Capturador::novo(monitor).map_err(|e| io::Error::other(format!("DXGI Desktop Duplication: {e}")))?;
    let r = win::monitor_da_saida(monitor).ok_or_else(|| io::Error::other(format!("monitor {monitor} indisponível")))?;
    let (w, h) = (r.w as usize, r.h as usize);
    for &nome in &cfg.encoders {
        let fps = if nome == "x264" { cfg.fps.min(30) } else { cfg.fps };
        let device = cap.device();
        let contexto = cap.contexto();
        let d3d11 = (!crate::config::video_compativel() && matches!(nome, "amf" | "nvenc"))
            .then_some((&device, &contexto));
        let mut enc = match Codificador::novo(lib, cfg.codec, nome, w, h, fps, cfg.mbps, cfg.fatias, d3d11) {
            Ok(e) => e,
            Err(e) => { eprintln!("  encoder {nome}: {e}"); continue; }
        };
        let inicio = Instant::now();
        while inicio.elapsed() < Duration::from_secs(3) {
            if enc.gpu_d3d11 {
                match cap.proximo_com(50, |textura, pts| enc.codifica_gpu(textura, pts, true).map_err(io::Error::other)) {
                    Ok(Some((pacote, chave))) if !pacote.is_empty() => {
                        let primeiro = QuadroCapturado { bgra: Vec::new(), pts: captura_dxgi::qpc_100us() };
                        return Ok((cap, enc, primeiro, pacote, chave));
                    }
                    Ok(Some(_)) => eprintln!("  encoder {nome}: nenhum pacote para o primeiro quadro"),
                    Ok(None) => {}
                    Err(e) => { eprintln!("  encoder {nome}: {e}"); break; }
                }
            } else {
                match cap.proximo(50)? {
                    Some(primeiro) => match enc.codifica(&primeiro.bgra, primeiro.pts, true) {
                        Ok((pacote, chave)) if !pacote.is_empty() => return Ok((cap, enc, primeiro, pacote, chave)),
                        Ok(_) => eprintln!("  encoder {nome}: nenhum pacote para o primeiro quadro"),
                        Err(e) => { eprintln!("  encoder {nome}: {e}"); break; }
                    },
                    None => {}
                }
            }
        }
        eprintln!("  encoder {nome}: captura inicial excedeu 3 s");
    }
    Err(io::Error::other("nenhum encoder H.264 funcionou"))
}
fn injetor_para(monitor: u32) -> Option<win::Injetor> {
    match win::monitor_da_saida(monitor) {
        Some(r) => {
            println!("  monitor {}: {}x{} em ({}, {}) no desktop", monitor + 1, r.w, r.h, r.x, r.y);
            Some(win::Injetor::novo(r))
        }
        None => {
            eprintln!("aviso: não achei o monitor {} pelo DXGI — mouse/teclado desligados", monitor + 1);
            None
        }
    }
}

pub fn config_emissor(mbps: f64) -> ConfigEmissor {
    // A taxa do codificador é fixa nesta versão: o ritmo nunca pode ficar abaixo dela.
    ConfigEmissor { inicial_bps: mbps * 1.5e6, min_bps: mbps * 1.2e6, max_bps: mbps * 2.5e6, ritmo: 3.0, perda_sim: 0.0, pular_acima_ms: None }
}

fn p50_p95_ms(amostras: &mut [u64]) -> String {
    if amostras.is_empty() { return "n/a".into(); }
    amostras.sort_unstable();
    format!("{:.1}/{:.1}", percentil(amostras, 0.5) as f64 / 1000.0, percentil(amostras, 0.95) as f64 / 1000.0)
}

/// Uma sessão inteira com quem vê. Volta quando quem vê desconecta ou some.
/// Se a captura cai (UAC, tela de bloqueio, troca de resolução…), tenta de novo a cada 1 s sem
/// derrubar a sessão: do outro lado a imagem só congela.
pub fn sessao(mut em: Emissor, cfg: CfgCaptura, monitor_inicial: u32, segundos: f64, parar: &AtomicBool) -> io::Result<()> {
    let monitores = win::conta_monitores().max(1);
    let mut monitor = monitor_inicial.min(monitores - 1);
    let lib = Libav::carrega().map_err(io::Error::other)?;
    let (cap0, mut encoder, primeiro, pacote, chave) = inicia_video(&lib, &cfg, monitor)?;
    let mut cap = Some(cap0);
    let ret = win::monitor_da_saida(monitor).ok_or_else(|| io::Error::other("monitor indisponível"))?;
    let (mut w, mut h) = (ret.w as u16, ret.h as u16);
    println!(
        "  captura: DXGI · {} na {} · {:.0} Mbps · até {} qps · {} fatias · {monitores} monitor(es)",
        cfg.codec.formato_ffmpeg().to_uppercase(),
        match encoder.nome { "amf" => "AMD (AMF)", "nvenc" => "NVIDIA (NVENC)", "qsv" => "Intel (QSV)", "mf" => "Media Foundation", _ => "CPU (x264)" },
        cfg.mbps,
        if encoder.nome == "x264" { cfg.fps.min(30) } else { cfg.fps },
        cfg.fatias
    );
    let mut injetor = injetor_para(monitor);
    let mut ultimo_quadro = primeiro.bgra;
    let mut ultimo_pts = primeiro.pts;
    let mut saida_gpu: Option<(i64, Vec<u8>, bool)> = None;
    let mut ultimo_envio = Instant::now();
    let mut ultimo_idr = primeiro.pts;
    let mut quadro_pendente = false;
    let mut canal = CanalRecebe::default();
    let inicio = agora_us();
    let mut prox_print = inicio + 1_000_000;
    let mut prox_tentativa = 0u64;
    let (mut seg_q, mut seg_chave, mut seg_ev, mut bytes_antes) = (0u32, 0u32, 0u32, 0u64);
    let mut idade_captura_us = Vec::new();
    let mut custo_captura_us = Vec::new();
    let mut custo_encoder_us = Vec::new();
    let primeiro_cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
    em.envia_quadro(&embala(primeiro_cab, &pacote), agora_us());
    seg_q += 1;
    seg_chave += chave as u32;
    println!("  {:>4} {:>6} {:>8} {:>7} {:>6} {:>7} {:>6} {:>7}", "t", "qps", "saiu", "fila", "rtt", "perd.", "chave", "entrada");

    loop {
        let mut recebeu = false;
        if let Some(c) = cap.as_mut() {
            if encoder.gpu_d3d11 {
                let intervalo = Duration::from_secs_f64(1.0 / cfg.fps.max(1) as f64);
                if Instant::now().duration_since(ultimo_envio) >= intervalo {
                    let inicio_captura = Instant::now();
                    match c.proximo_com(1, |textura, pts| {
                        let idr = pts.saturating_sub(ultimo_idr) >= 20_000;
                        let inicio_encoder = Instant::now();
                        let r = encoder.codifica_gpu(textura, pts, idr);
                        custo_encoder_us.push(inicio_encoder.elapsed().as_micros() as u64);
                        r.map(|(dados, chave)| (pts, dados, chave)).map_err(io::Error::other)
                    }) {
                        Ok(Some((pts, dados, chave))) => {
                            custo_captura_us.push(inicio_captura.elapsed().as_micros() as u64);
                            idade_captura_us.push(captura_dxgi::qpc_100us().saturating_sub(pts).max(0) as u64 * 100);
                            saida_gpu = Some((pts, dados, chave));
                            recebeu = true;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            eprintln!("  captura/encoder D3D11 interrompido ({e}) — congelando a imagem e tentando de novo");
                            cap = None;
                            prox_tentativa = agora_us() + 1_000_000;
                        }
                    }
                } else if let Err(e) = c.proximo_com(1, |_textura, _pts| Ok(())) {
                    eprintln!("  captura DXGI interrompida ({e}) — congelando a imagem e tentando de novo");
                    cap = None;
                    prox_tentativa = agora_us() + 1_000_000;
                }
            } else {
                let inicio_captura = Instant::now();
                match c.proximo(1) {
                    Ok(Some(q)) => {
                        custo_captura_us.push(inicio_captura.elapsed().as_micros() as u64);
                        idade_captura_us.push(captura_dxgi::qpc_100us().saturating_sub(q.pts).max(0) as u64 * 100);
                        ultimo_quadro = q.bgra;
                        ultimo_pts = q.pts;
                        quadro_pendente = true;
                        recebeu = true;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("  captura DXGI interrompida ({e}) — congelando a imagem e tentando de novo");
                        cap = None;
                        prox_tentativa = agora_us() + 1_000_000;
                    }
                }
            }
        }
        em.bombeia()?;

        let mut troca: Option<u32> = None;
        while let Some(b) = em.outros.pop_front() {
            if let Some((s, evs)) = le_entrada(&b) {
                let (novos, ack) = canal.recebe(s, &evs);
                for e in novos {
                    match e {
                        Ev::Controle { cmd: CMD_MONITOR, arg } => troca = Some(arg as u32),
                        Ev::Controle { cmd: CMD_DESCONECTAR, .. } => {
                            em.envia_cru(&pacote_ack(ack));
                            println!("  quem via desconectou");
                            return Ok(());
                        }
                        Ev::Controle { .. } => {}
                        e => {
                            if let Some(inj) = &injetor {
                                inj.aplica(e, w, h);
                                seg_ev += 1;
                            }
                        }
                    }
                }
                em.envia_cru(&pacote_ack(ack));
            }
        }

        if let Some(novo) = troca.filter(|&m| m < monitores && m != monitor) {
            monitor = novo;
            let (nova_cap, novo_encoder, primeiro, pacote, chave) = inicia_video(&lib, &cfg, monitor)?;
            cap = Some(nova_cap);
            encoder = novo_encoder;
            (w, h) = {
                let r = win::monitor_da_saida(monitor).ok_or_else(|| io::Error::other("monitor indisponível"))?;
                (r.w as u16, r.h as u16)
            };
            ultimo_quadro = primeiro.bgra;
            ultimo_pts = primeiro.pts;
            ultimo_envio = Instant::now();
            ultimo_idr = primeiro.pts;
            saida_gpu = None;
            quadro_pendente = false;
            injetor = injetor_para(monitor);
            prox_tentativa = 0;
            let cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
            em.envia_quadro(&embala(cab, &pacote), agora_us());
            seg_q += 1;
            seg_chave += chave as u32;
            recebeu = true;
            println!("  trocando pro monitor {} · encoder {}", monitor + 1, encoder.nome);
        }

        let t = agora_us();
        if parar.load(Ordering::Relaxed) {
            for _ in 0..3 { em.envia_cru(&aperto::pacote_resposta(aperto::ENCERRADO)); }
            println!("  acesso encerrado por quem está neste PC");
            return Ok(());
        }
        if cap.is_none() && t >= prox_tentativa {
            match inicia_video(&lib, &cfg, monitor) {
                Ok((nova_cap, novo_encoder, primeiro, pacote, chave)) => {
                    cap = Some(nova_cap);
                    encoder = novo_encoder;
                    ultimo_quadro = primeiro.bgra;
                    ultimo_pts = primeiro.pts;
                    ultimo_envio = Instant::now();
                    ultimo_idr = primeiro.pts;
                    saida_gpu = None;
                    quadro_pendente = false;
                    (w, h) = {
                        let r = win::monitor_da_saida(monitor).ok_or_else(|| io::Error::other("monitor indisponível"))?;
                        (r.w as u16, r.h as u16)
                    };
                    injetor = injetor_para(monitor);
                    let cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
                    em.envia_quadro(&embala(cab, &pacote), agora_us());
                    seg_q += 1;
                    seg_chave += chave as u32;
                    recebeu = true;
                    println!("  captura voltou no monitor {} com {}", monitor + 1, encoder.nome);
                }
                Err(e) => {
                    eprintln!("  captura ainda indisponível: {e}");
                    prox_tentativa = t + 1_000_000;
                }
            }
        }

        if let Some((pts, dados, chave)) = saida_gpu.take() {
            if !dados.is_empty() {
                let cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
                em.envia_quadro(&embala(cab, &dados), agora_us());
                seg_q += 1;
                seg_chave += chave as u32;
                if chave { ultimo_idr = pts; }
            }
            ultimo_pts = pts;
            ultimo_envio = Instant::now();
            quadro_pendente = false;
        }

        let fps = if encoder.nome == "x264" { cfg.fps.min(30) } else { cfg.fps };
        let intervalo = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
        let repetir = Duration::from_secs_f64(1.0 / 30.0);
        let agora = Instant::now();
        let codificar_novo = quadro_pendente && agora.duration_since(ultimo_envio) >= intervalo;
        let codificar_repetido = !quadro_pendente && agora.duration_since(ultimo_envio) >= repetir;
        if encoder.gpu_d3d11 && codificar_repetido {
            let pts = captura_dxgi::qpc_100us();
            let inicio_encoder = Instant::now();
            let (dados, chave) = encoder.codifica_gpu_repetido(pts).map_err(io::Error::other)?;
            custo_encoder_us.push(inicio_encoder.elapsed().as_micros() as u64);
            if !dados.is_empty() {
                let cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
                em.envia_quadro(&embala(cab, &dados), agora_us());
                seg_q += 1;
                seg_chave += chave as u32;
                if chave { ultimo_idr = pts; }
            }
            ultimo_pts = pts;
            ultimo_envio = agora;
        } else if !encoder.gpu_d3d11 && (codificar_novo || codificar_repetido) {
            let pts = if codificar_novo { ultimo_pts } else { captura_dxgi::qpc_100us() };
            let idr = pts.saturating_sub(ultimo_idr) >= 20_000;
            let inicio_encoder = Instant::now();
            let (dados, chave) = encoder.codifica(&ultimo_quadro, pts, idr).map_err(io::Error::other)?;
            custo_encoder_us.push(inicio_encoder.elapsed().as_micros() as u64);
            if !dados.is_empty() {
                let cab = CabQuadro { codec: cfg.codec, chave, largura: w, altura: h, monitor: monitor as u8, monitores: monitores as u8 };
                em.envia_quadro(&embala(cab, &dados), agora_us());
                seg_q += 1;
                seg_chave += chave as u32;
                if chave { ultimo_idr = pts; }
            }
            ultimo_envio = agora;
            quadro_pendente = false;
        }

        if segundos > 0.0 && t.saturating_sub(inicio) > (segundos * 1e6) as u64 {
            println!("  fim ({segundos:.0} s)");
            println!("  etapas p50/p95 ms · apresentação→cópia DXGI {} · chamada DXGI {} · libavcodec {}", p50_p95_ms(&mut idade_captura_us), p50_p95_ms(&mut custo_captura_us), p50_p95_ms(&mut custo_encoder_us));
            return Ok(());
        }
        if t.saturating_sub(em.ultimo_contato_us) > 5_000_000 {
            println!("  quem via sumiu (5 s sem resposta) — encerrando");
            return Ok(());
        }
        if t >= prox_print {
            prox_print += 1_000_000;
            em.rtts.sort_unstable();
            let r = em.ultimo_retorno.unwrap_or_default();
            println!(
                "  {:>3}s {:>6} {:>6.1}Mb {:>5}ms {:>4}ms {:>7} {:>6} {:>7}",
                (t - inicio) / 1_000_000,
                seg_q,
                (em.bytes_enviados - bytes_antes) as f64 * 8.0 / 1e6,
                ms(r.fila_us as u64),
                ms(percentil(&em.rtts, 0.5)),
                r.perdidos,
                seg_chave,
                seg_ev
            );
            em.rtts.clear();
            bytes_antes = em.bytes_enviados;
            (seg_q, seg_chave, seg_ev) = (0, 0, 0);
        }
        if !recebeu && em.folga_us() > 1500 { std::thread::sleep(Duration::from_millis(1)); }
    }
}
// ---------------------------------------------------------------- aperto de mão (lado acessado)

/// Tentativas de senha erradas (pra bloquear quem tenta adivinhar).
pub type Falhas = Arc<Mutex<VecDeque<Instant>>>;
const MAX_FALHAS: usize = 5;
const JANELA_FALHAS: Duration = Duration::from_secs(600);

fn bloqueado(f: &Falhas) -> bool {
    let mut f = f.lock().unwrap();
    while f.front().is_some_and(|t| t.elapsed() > JANELA_FALHAS) {
        f.pop_front();
    }
    f.len() >= MAX_FALHAS
}

fn manda_resposta(em: &mut Emissor, r: u8) {
    for _ in 0..3 {
        em.envia_cru(&aperto::pacote_resposta(r));
    }
}

/// Faz o aperto de mão. Some(nome de quem entrou) com a cifra já ligada; None = não entrou.
pub fn aperto_de_mao(em: &mut Emissor, id: &Identidade, codigo: u32, senha: &str, estado: &Arc<Mutex<EstadoAnfitriao>>, falhas: &Falhas, aceitar_tudo: bool, prazo: Duration) -> io::Result<Option<String>> {
    let par = em.par();
    let d = aperto::desafio(id, codigo, &aperto::meu_nome());
    let inicio = Instant::now();
    let mut ultimo = None::<Instant>;
    let pedido = loop {
        if inicio.elapsed() > prazo {
            registro::anota(par, "?", "-", "não respondeu ao desafio");
            return Ok(None);
        }
        if ultimo.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
            em.envia_cru(&d.pacote);
            ultimo = Some(Instant::now());
        }
        em.bombeia()?;
        if let Some(p) = std::iter::from_fn(|| em.outros.pop_front()).find_map(|b| aperto::le_pedido(&b)) {
            break p;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let nome = if pedido.nome.is_empty() { "(sem nome)".to_string() } else { pedido.nome.clone() };

    let (cifra, modo) = match pedido.modo {
        aperto::MODO_SENHA => {
            if bloqueado(falhas) {
                manda_resposta(em, aperto::BLOQUEADO);
                registro::anota(par, &nome, "senha", "BLOQUEADO (tentativas erradas demais)");
                return Ok(None);
            }
            if !d.confere_senha(&pedido, senha) {
                falhas.lock().unwrap().push_back(Instant::now());
                manda_resposta(em, aperto::SENHA_ERRADA);
                registro::anota(par, &nome, "senha", "senha errada");
                return Ok(None);
            }
            (d.cifra(&pedido, Some(senha)), "senha")
        }
        aperto::MODO_ACEITE => {
            if !aceitar_tudo {
                // Pergunta na janela do Silli; 30 s pra responder.
                let pid = u64::from_le_bytes(crate::config::aleatorio::<8>());
                {
                    let mut e = estado.lock().unwrap();
                    e.pedido = Some(PedidoAceite { nome: nome.clone(), de: par, id: pid });
                    e.decisao = None;
                }
                let inicio = Instant::now();
                let mut ultimo = None::<Instant>;
                let mut decisao = None;
                while inicio.elapsed() < Duration::from_secs(30) {
                    if ultimo.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                        em.envia_cru(&aperto::pacote_resposta(aperto::AGUARDANDO));
                        ultimo = Some(Instant::now());
                    }
                    em.bombeia()?;
                    em.outros.clear();
                    if let Some((i, sim)) = estado.lock().unwrap().decisao {
                        if i == pid {
                            decisao = Some(sim);
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                estado.lock().unwrap().pedido = None;
                match decisao {
                    Some(true) => {}
                    Some(false) => {
                        manda_resposta(em, aperto::RECUSADO);
                        registro::anota(par, &nome, "aceite", "recusado pelo usuário");
                        return Ok(None);
                    }
                    None => {
                        manda_resposta(em, aperto::SEM_RESPOSTA);
                        registro::anota(par, &nome, "aceite", "ninguém respondeu (30 s)");
                        return Ok(None);
                    }
                }
            }
            (d.cifra(&pedido, None), "aceite")
        }
        _ => return Ok(None),
    };
    manda_resposta(em, aperto::ACEITO);
    em.ativa_cifra(cifra);
    registro::anota(par, &nome, modo, "entrou");
    Ok(Some(nome))
}

// ---------------------------------------------------------------- anfitrião (registrado no ponto)

#[derive(Clone, Debug)]
pub struct PedidoAceite {
    pub nome: String,
    pub de: SocketAddr,
    pub id: u64,
}

#[derive(Clone, Default)]
pub struct EstadoAnfitriao {
    pub codigo: u32,
    pub senha: String,
    /// Texto curto pra tela inicial ("pronto", "sem contato com o ponto de encontro"…).
    pub situacao: String,
    /// Quem está acessando agora (endereço, nome).
    pub em_sessao: Option<(SocketAddr, String)>,
    /// Alguém pediu pra entrar sem senha: a janela pergunta.
    pub pedido: Option<PedidoAceite>,
    /// Resposta da janela: (id do pedido, aceitou?).
    pub decisao: Option<(u64, bool)>,
    /// A janela pediu pra encerrar o acesso em andamento.
    pub encerrar: Arc<AtomicBool>,
}

/// Fica pra sempre: registra o código a cada 5 s e atende cada CHAMADA (uma sessão por vez).
pub fn roda(mut cfg: Config, estado: Arc<Mutex<EstadoAnfitriao>>, cap: CfgCaptura, aceitar_tudo: bool) {
    let (sock, lan_ativa) = match UdpSocket::bind(("0.0.0.0", PORTA_LAN)) {
        Ok(sock) => (sock, true),
        Err(e) => {
            eprintln!("anfitrião: descoberta LAN indisponível em UDP {PORTA_LAN}: {e}");
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return };
            (sock, false)
        }
    };
    let atualiza = |f: &dyn Fn(&mut EstadoAnfitriao)| {
        if let Ok(mut e) = estado.lock() {
            f(&mut e);
        }
    };
    atualiza(&|e| {
        e.codigo = cfg.codigo;
        e.senha = cfg.senha.clone();
        e.situacao = if lan_ativa { "pronto na rede local" } else { "procurando o ponto de encontro…" }.into();
    });
    let chave = Identidade::de_semente(cfg.identidade).publica();
    let (tx_pontos, rx_pontos) = std::sync::mpsc::channel();
    let pontos_cfg = cfg.pontos.clone();
    std::thread::spawn(move || {
        let pontos: Vec<SocketAddr> = pontos_cfg.iter().filter_map(|p| resolve(p, silli_ponto::PORTA_PADRAO)).collect();
        let _ = tx_pontos.send(pontos);
    });
    let mut pontos = Vec::new();
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let porta = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    let mut ultimo_registro: Option<Instant> = None;
    let mut ultima_resposta: Option<Instant> = None;
    let mut atendidos: HashSet<u32> = HashSet::new();
    let mut redes = crate::lan::SubRedes::locais();
    let mut oferta_lan: Option<(SocketAddr, u32, Instant)> = None;
    let mut ultima_oferta: Option<Instant> = None;
    let ocupado = Arc::new(AtomicBool::new(false));
    let falhas: Falhas = Arc::default();
    let mut buf = [0u8; 1500];

    loop {
        if let Ok(resolvidos) = rx_pontos.try_recv() {
            pontos = resolvidos;
            ultimo_registro = None;
        }
        // A cada 5 s: além de manter o código no ar, isso mantém aberto o caminho no NAT por onde a
        // CHAMADA chega. Medido em 05/11: o NAT da rede esqueceu o caminho em menos de ~12 s.
        if ultimo_registro.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            if ultimo_registro.is_some() && lan_ativa {
                redes = crate::lan::SubRedes::locais();
            }
            for p in &pontos {
                let locais = candidato_local(*p, porta);
                let _ = sock.send_to(&Msg::Registra { codigo: cfg.codigo, dono: cfg.dono, chave, locais }.bytes(), p);
            }
            ultimo_registro = Some(Instant::now());
            if !ocupado.load(Ordering::Relaxed) && (ultima_resposta.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) || pontos.is_empty()) {
                atualiza(&|e| e.situacao = if lan_ativa { "pronto na rede local" } else { "sem contato com o ponto de encontro" }.into());
            }
        }
        let Ok((n, de)) = sock.recv_from(&mut buf) else { continue };
        let (lista, local) = match Msg::le(&buf[..n]) {
            Some(Msg::ProcuraLan { codigo, pedido })
                if lan_ativa && codigo == cfg.codigo && redes.contem_par(de)
                    && !ocupado.load(Ordering::Relaxed) =>
            {
                let mesma = oferta_lan.is_some_and(|(par, id, t)| {
                    par == de && id == pedido && t.elapsed() < crate::lan::ESPERA
                });
                let disponivel = oferta_lan.is_none_or(|(_, _, t)| t.elapsed() >= crate::lan::ESPERA);
                if (mesma || disponivel) && ultima_oferta.is_none_or(|t| t.elapsed() >= crate::lan::REPETE / 2) {
                    let agora = Instant::now();
                    if !mesma {
                        oferta_lan = Some((de, pedido, agora));
                    }
                    ultima_oferta = Some(agora);
                    let _ = sock.send_to(&Msg::EncontradoLan { codigo, pedido, chave }.bytes(), de);
                }
                continue;
            }
            Some(Msg::ChamadaLan { codigo, pedido })
                if lan_ativa && codigo == cfg.codigo
                    && oferta_lan.is_some_and(|(par, id, t)| {
                        par == de && id == pedido && t.elapsed() < crate::lan::ESPERA
                    }) =>
            {
                oferta_lan = None;
                (vec![de], true)
            }
            Some(Msg::Registrado { situacao: OK, publico }) if pontos.contains(&de) => {
                if ultima_resposta.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    println!("anfitrião: código {} registrado (o ponto me vê como {publico})", silli_ponto::formata_codigo(cfg.codigo));
                }
                ultima_resposta = Some(Instant::now());
                if !ocupado.load(Ordering::Relaxed) {
                    atualiza(&|e| e.situacao = "pronto pra receber acesso".into());
                }
                continue;
            }
            Some(Msg::Registrado { situacao: EM_USO, .. }) if pontos.contains(&de) => {
                // Código de outro PC: sorteia outro e registra de novo.
                cfg.codigo = crate::config::gera_codigo();
                let _ = cfg.salva();
                let c = cfg.codigo;
                atualiza(&|e| e.codigo = c);
                ultimo_registro = None;
                continue;
            }
            Some(Msg::Chamada { codigo, pedido, candidatos }) if pontos.contains(&de) && codigo == cfg.codigo => {
                if ocupado.load(Ordering::Relaxed) || !atendidos.insert(pedido) {
                    continue;
                }
                println!("anfitrião: chamada (pedido {pedido}) — tentando {candidatos:?}");
                (candidatos.into_iter().map(SocketAddr::V4).collect(), false)
            }
            _ => continue,
        };
        if ocupado.swap(true, Ordering::Relaxed) {
            continue;
        }
        let (estado2, ocupado2, cap2, senha, cod, semente, falhas2) = (estado.clone(), ocupado.clone(), cap.clone(), cfg.senha.clone(), cfg.codigo, cfg.identidade, falhas.clone());
        std::thread::spawn(move || {
            let marca = |s: String, quem: Option<(SocketAddr, String)>| {
                if let Ok(mut e) = estado2.lock() {
                    e.situacao = s;
                    e.em_sessao = quem;
                }
            };
            let r = (|| -> io::Result<()> {
                let s = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
                let prazo_rede = if local { Duration::from_millis(400) } else { Duration::from_secs(6) };
                let prazo_aperto = if local { Duration::from_millis(700) } else { Duration::from_secs(8) };
                let mut em = Emissor::conecta_algum(s, &lista, config_emissor(cap2.mbps), prazo_rede)?;
                let par = em.par();
                marca(format!("{par} está tentando entrar…"), None);
                let id = Identidade::de_semente(semente);
                let Some(nome) = aperto_de_mao(&mut em, &id, cod, &senha, &estado2, &falhas2, aceitar_tudo, prazo_aperto)? else {
                    return Ok(());
                };
                let parar = estado2.lock().unwrap().encerrar.clone();
                parar.store(false, Ordering::Relaxed);
                marca(format!("{nome} ({par}) está acessando este PC"), Some((par, nome.clone())));
                let r = sessao(em, cap2, 0, 0.0, &parar);
                registro::anota(par, &nome, "-", "saiu");
                r
            })();
            if let Err(e) = r {
                println!("anfitrião: sessão terminou com erro: {e}");
            }
            marca("pronto pra receber acesso".into(), None);
            ocupado2.store(false, Ordering::Relaxed);
        });
    }
}
