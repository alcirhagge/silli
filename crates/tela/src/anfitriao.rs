//! O lado ACESSADO: captura a tela, comprime, manda e aplica mouse/teclado.
//! Também o "anfitrião": fica registrado no ponto de encontro e atende quem chama pelo código.

use crate::aperto::{self, Identidade};
use crate::config::Config;
use crate::registro;
use crate::entrada::{le_entrada, pacote_ack, CanalRecebe, Ev, CMD_DESCONECTAR, CMD_MONITOR};
use crate::quadro::{embala, CabQuadro};
use crate::rtp::{Codec, Desempacotador};
use crate::util::{abre, candidato_local, ms, resolve, vigia_stderr, Filho};
use crate::win;
use silli_ponto::{Msg, EM_USO, OK};
use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::relogio::{agora_us, percentil};
use std::collections::{HashSet, VecDeque};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// QP máximo (quanto o encoder pode "borrar"): 20 no quadro-chave, 24 nos outros. Desktop é texto:
/// melhor estourar a taxa por um instante do que entregar letra borrada. Tela parada continua barata.
const QP_MAX_I: u32 = 20;
const QP_MAX_P: u32 = 24;

#[derive(Clone)]
pub struct CfgCaptura {
    pub ffmpeg: PathBuf,
    pub fps: u32,
    pub mbps: f64,
    /// Padrão 6 fatias em H.264: medido do lado que decodifica, 3,0 ms (p95 5,1) contra 9,6 (p95 25–29)
    /// do HEVC — o decodificador HEVC não paraleliza fatias; o H.264 sim, sem segurar quadro.
    pub fatias: u32,
    /// Padrão: quadros constantes mesmo com a tela parada (repetido comprime pra quase nada).
    pub so_mudancas: bool,
    pub codec: Codec,
    pub encoders: Vec<&'static str>,
}

impl Default for CfgCaptura {
    fn default() -> Self {
        Self {
            ffmpeg: crate::util::acha_arquivo("ffmpeg.exe").unwrap_or_else(|| PathBuf::from("ffmpeg")),
            fps: 60,
            mbps: 20.0,
            fatias: 6,
            so_mudancas: false,
            codec: Codec::H264,
            encoders: vec!["amf", "nvenc", "x264"],
        }
    }
}

fn args_encoder(enc: &str, codec: Codec, mbps: f64, fatias: u32) -> Vec<String> {
    let b = format!("{}k", (mbps * 1000.0) as u32);
    let pico = format!("{}k", (mbps * 2000.0) as u32);
    let buf = format!("{}k", (mbps * 1000.0 / 4.0).max(500.0) as u32); // ~250 ms de buffer
    let nome = |h: &str, hv: &str| if codec == Codec::Hevc { hv.to_string() } else { h.to_string() };
    let mut v: Vec<String> = match enc {
        "amf" => vec![
            "-c:v".into(), nome("h264_amf", "hevc_amf"),
            "-usage".into(), "ultralowlatency".into(),
            "-quality".into(), "balanced".into(),
            "-header_insertion_mode".into(), "idr".into(),
            // padrão do AMF é async_depth 16: até 16 quadros presos dentro da placa
            "-async_depth".into(), "1".into(),
            "-latency".into(), "1".into(),
            "-rc".into(), "vbr_latency".into(),
            "-max_qp_i".into(), QP_MAX_I.to_string(), "-max_qp_p".into(), QP_MAX_P.to_string(),
            "-b:v".into(), b, "-maxrate".into(), pico, "-bufsize".into(), buf,
        ],
        "nvenc" => vec![
            "-c:v".into(), nome("h264_nvenc", "hevc_nvenc"),
            "-preset".into(), "p2".into(), "-tune".into(), "ull".into(),
            "-rc".into(), "vbr".into(), "-delay".into(), "0".into(), "-zerolatency".into(), "1".into(),
            "-qmax".into(), QP_MAX_P.to_string(),
            "-b:v".into(), b, "-maxrate".into(), pico, "-bufsize".into(), buf,
        ],
        // Sem placa: x264 na CPU (só H.264). A imagem precisa descer da GPU.
        _ => vec![
            "-vf".into(), "hwdownload,format=bgra".into(),
            "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-tune".into(), "zerolatency".into(),
            "-pix_fmt".into(), "yuv420p".into(), "-qmax".into(), QP_MAX_P.to_string(),
            "-b:v".into(), b, "-maxrate".into(), pico, "-bufsize".into(), buf,
        ],
    };
    // Sem quadros B; quadro-chave a cada 120 quadros (~2 s a 60 qps), pra se recuperar de perda.
    v.extend(["-bf", "0", "-g", "120"].map(String::from));
    if fatias > 1 {
        v.extend(["-slices".to_string(), fatias.to_string()]);
    }
    v
}

struct Captura {
    filho: Filho,
    enc: &'static str,
    codec: Codec,
    /// Primeiro pacote RTP (consumido no teste do encoder; traz os parâmetros do vídeo).
    primeiro: Vec<u8>,
    dims: Arc<(AtomicU32, AtomicU32)>,
}

/// Sobe o ffmpeg capturando `monitor`, tentando os encoders em ordem até um produzir imagem.
fn inicia_captura(cfg: &CfgCaptura, monitor: u32, rtp_sock: &UdpSocket, em: &mut Emissor, avisa: bool) -> io::Result<Captura> {
    let porta_rtp = rtp_sock.local_addr()?.port();
    let mut buf = vec![0u8; 65536];
    for &enc in &cfg.encoders {
        let codec = if enc == "x264" { Codec::H264 } else { cfg.codec };
        // draw_mouse=0: o cursor aparece do lado de quem vê, desenhado lá (instantâneo).
        let captura = format!("ddagrab=output_idx={monitor}:framerate={}:draw_mouse=0:dup_frames={}", cfg.fps, if cfg.so_mudancas { 0 } else { 1 });
        let mut cmd = Command::new(&cfg.ffmpeg);
        cmd.args(["-hide_banner", "-nostdin", "-loglevel", "level+info"])
            .args(["-f", "lavfi", "-i", &captura])
            .args(args_encoder(enc, codec, cfg.mbps, cfg.fatias))
            .args(["-fps_mode", "passthrough", "-bsf:v", "dump_extra=freq=keyframe"])
            .args(["-f", "rtp", "-payload_type", "96", &format!("rtp://127.0.0.1:{porta_rtp}?pkt_size=1300")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // Sem janela de console pro ffmpeg (o app roda sem console).
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut filho = cmd
            .spawn()
            .map_err(|e| io::Error::new(e.kind(), format!("não consegui rodar {} ({e}) — o ffmpeg.exe está ao lado do silli.exe?", cfg.ffmpeg.display())))?;
        let dims = Arc::new((AtomicU32::new(0), AtomicU32::new(0)));
        vigia_stderr(&mut filho, "ffmpeg", Some(dims.clone()));
        let mut filho = Filho(filho);
        let t0 = agora_us();
        while agora_us() - t0 < 4_000_000 {
            if let Ok((n, _)) = rtp_sock.recv_from(&mut buf) {
                return Ok(Captura { filho, enc, codec, primeiro: buf[..n].to_vec(), dims });
            }
            if let Ok(Some(st)) = filho.0.try_wait() {
                if avisa {
                    eprintln!("  encoder {enc} não rolou (ffmpeg saiu: {st})");
                }
                break;
            }
            em.bombeia()?;
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    Err(io::Error::other("nenhum encoder funcionou"))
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

/// Uma sessão inteira com quem vê. Volta quando quem vê desconecta ou some.
/// Se a captura cai (UAC, tela de bloqueio, troca de resolução…), tenta de novo a cada 1 s sem
/// derrubar a sessão: do outro lado a imagem só congela.
pub fn sessao(mut em: Emissor, mut cfg: CfgCaptura, monitor_inicial: u32, segundos: f64, parar: &AtomicBool) -> io::Result<()> {
    let monitores = win::conta_monitores().max(1);
    let mut monitor = monitor_inicial.min(monitores - 1);
    let rtp_sock = abre(SocketAddr::from(([127, 0, 0, 1], 0)), 16 << 20, 64 << 10)?;
    rtp_sock.set_nonblocking(true)?;

    let mut cap = Some(inicia_captura(&cfg, monitor, &rtp_sock, &mut em, true)?);
    let c0 = cap.as_ref().unwrap();
    cfg.encoders = vec![c0.enc]; // nas reconexões e trocas de monitor, direto no que funcionou
    println!(
        "  captura: {} na {} · {:.0} Mbps (picos até {:.0}) · {} qps · {} fatias · {monitores} monitor(es)",
        c0.codec.formato_ffmpeg().to_uppercase(),
        match c0.enc { "amf" => "AMD (AMF)", "nvenc" => "NVIDIA (NVENC)", _ => "CPU (x264)" },
        cfg.mbps,
        cfg.mbps * 2.0,
        cfg.fps,
        cfg.fatias
    );
    let mut injetor = injetor_para(monitor);
    let mut desemp = Desempacotador::new(c0.codec);
    let _ = desemp.empurra(&c0.primeiro);
    let (mut w, mut h) = (0u32, 0u32);
    println!("  {:>4} {:>6} {:>8} {:>7} {:>6} {:>7} {:>6} {:>7}", "t", "qps", "saiu", "fila", "rtt", "perd.", "chave", "entrada");

    let mut canal = CanalRecebe::default();
    let mut buf = vec![0u8; 65536];
    let inicio = agora_us();
    let mut prox_print = inicio + 1_000_000;
    let mut prox_tentativa = 0u64;
    let (mut seg_q, mut seg_chave, mut seg_ev, mut bytes_antes) = (0u32, 0u32, 0u32, 0u64);

    loop {
        let mut chegou = false;
        if let Some(c) = &cap {
            loop {
                match rtp_sock.recv_from(&mut buf) {
                    Ok((n, _)) => {
                        chegou = true;
                        if let Some((q, chave)) = desemp.empurra(&buf[..n]) {
                            // Sem resolução o outro lado não abre o decodificador: espera o ffmpeg dizer.
                            let t_espera = agora_us();
                            while w == 0 && agora_us() - t_espera < 2_000_000 {
                                (w, h) = (c.dims.0.load(Ordering::Relaxed), c.dims.1.load(Ordering::Relaxed));
                                if w == 0 {
                                    std::thread::sleep(Duration::from_millis(5));
                                }
                            }
                            if w == 0 {
                                continue;
                            }
                            let cab = CabQuadro { codec: c.codec, chave, largura: w as u16, altura: h as u16, monitor: monitor as u8, monitores: monitores as u8 };
                            em.envia_quadro(&embala(cab, &q), agora_us());
                            seg_q += 1;
                            seg_chave += chave as u32;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        em.bombeia()?;

        // Mouse/teclado/comandos de quem vê: aplica em ordem e confirma.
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
                                inj.aplica(e, w as u16, h as u16);
                                seg_ev += 1;
                            }
                        }
                    }
                }
                em.envia_cru(&pacote_ack(ack));
            }
        }
        if let Some(novo) = troca.filter(|&m| m < monitores && m != monitor) {
            cap = None; // mata o ffmpeg do monitor antigo
            while rtp_sock.recv_from(&mut buf).is_ok() {}
            monitor = novo;
            println!("  trocando pro monitor {}…", monitor + 1);
            injetor = injetor_para(monitor);
            prox_tentativa = 0;
        }

        let t = agora_us();
        if parar.load(Ordering::Relaxed) {
            // O dono deste PC clicou em "Encerrar acesso": avisa quem vê e sai.
            for _ in 0..3 {
                em.envia_cru(&aperto::pacote_resposta(aperto::ENCERRADO));
            }
            println!("  acesso encerrado por quem está neste PC");
            return Ok(());
        }
        // Captura caída (UAC, bloqueio…): tenta de novo, sem derrubar a sessão.
        if let Some(c) = cap.as_mut() {
            if let Ok(Some(st)) = c.filho.0.try_wait() {
                println!("  captura interrompida ({st}) — provavelmente UAC ou tela de bloqueio; tentando de novo…");
                cap = None;
                prox_tentativa = t + 1_000_000;
            }
        }
        if cap.is_none() && t >= prox_tentativa {
            while rtp_sock.recv_from(&mut buf).is_ok() {}
            match inicia_captura(&cfg, monitor, &rtp_sock, &mut em, false) {
                Ok(c) => {
                    desemp = Desempacotador::new(c.codec);
                    let _ = desemp.empurra(&c.primeiro);
                    (w, h) = (0, 0);
                    println!("  captura de volta (monitor {})", monitor + 1);
                    cap = Some(c);
                }
                Err(_) => prox_tentativa = agora_us() + 1_000_000,
            }
        }

        if segundos > 0.0 && t - inicio > (segundos * 1e6) as u64 {
            println!("  fim ({segundos:.0} s)");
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
        if !chegou && em.folga_us() > 1500 {
            std::thread::sleep(Duration::from_millis(1));
        }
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
pub fn aperto_de_mao(em: &mut Emissor, id: &Identidade, codigo: u32, senha: &str, estado: &Arc<Mutex<EstadoAnfitriao>>, falhas: &Falhas, aceitar_tudo: bool) -> io::Result<Option<String>> {
    let par = em.par();
    let d = aperto::desafio(id, codigo, &aperto::meu_nome());
    let inicio = Instant::now();
    let mut ultimo = None::<Instant>;
    let pedido = loop {
        if inicio.elapsed() > Duration::from_secs(8) {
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
    let atualiza = |f: &dyn Fn(&mut EstadoAnfitriao)| {
        if let Ok(mut e) = estado.lock() {
            f(&mut e);
        }
    };
    atualiza(&|e| {
        e.codigo = cfg.codigo;
        e.senha = cfg.senha.clone();
        e.situacao = "procurando o ponto de encontro…".into();
    });
    let chave = Identidade::de_semente(cfg.identidade).publica();
    let pontos: Vec<SocketAddr> = cfg.pontos.iter().filter_map(|p| resolve(p, silli_ponto::PORTA_PADRAO)).collect();
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let porta = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    let mut ultimo_registro: Option<Instant> = None;
    let mut ultima_resposta: Option<Instant> = None;
    let mut atendidos: HashSet<u32> = HashSet::new();
    let ocupado = Arc::new(AtomicBool::new(false));
    let falhas: Falhas = Arc::default();
    let mut buf = [0u8; 1500];

    loop {
        // A cada 5 s: além de manter o código no ar, isso mantém aberto o caminho no NAT por onde a
        // CHAMADA chega. Medido em 05/11: o NAT da rede esqueceu o caminho em menos de ~12 s.
        if ultimo_registro.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            for p in &pontos {
                let locais = candidato_local(*p, porta);
                let _ = sock.send_to(&Msg::Registra { codigo: cfg.codigo, dono: cfg.dono, chave, locais }.bytes(), p);
            }
            ultimo_registro = Some(Instant::now());
            if ultima_resposta.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) || pontos.is_empty() {
                atualiza(&|e| e.situacao = "sem contato com o ponto de encontro (código indisponível)".into());
            }
        }
        let Ok((n, de)) = sock.recv_from(&mut buf) else { continue };
        if !pontos.contains(&de) {
            continue;
        }
        match Msg::le(&buf[..n]) {
            Some(Msg::Registrado { situacao: OK, publico }) => {
                if ultima_resposta.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    println!("anfitrião: código {} registrado (o ponto me vê como {publico})", silli_ponto::formata_codigo(cfg.codigo));
                }
                ultima_resposta = Some(Instant::now());
                if !ocupado.load(Ordering::Relaxed) {
                    atualiza(&|e| e.situacao = "pronto pra receber acesso".into());
                }
            }
            Some(Msg::Registrado { situacao: EM_USO, .. }) => {
                // Código de outro PC: sorteia outro e registra de novo.
                cfg.codigo = crate::config::gera_codigo();
                let _ = cfg.salva();
                let c = cfg.codigo;
                atualiza(&|e| e.codigo = c);
                ultimo_registro = None;
            }
            Some(Msg::Chamada { codigo, pedido, candidatos }) if codigo == cfg.codigo => {
                if !atendidos.insert(pedido) || ocupado.load(Ordering::Relaxed) {
                    continue;
                }
                let lista: Vec<SocketAddr> = candidatos.iter().map(|a: &SocketAddrV4| SocketAddr::V4(*a)).collect();
                println!("anfitrião: chamada (pedido {pedido}) — tentando {lista:?}");
                ocupado.store(true, Ordering::Relaxed);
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
                        let mut em = Emissor::conecta_algum(s, &lista, config_emissor(cap2.mbps), Duration::from_secs(6))?;
                        let par = em.par();
                        marca(format!("{par} está tentando entrar…"), None);
                        let id = Identidade::de_semente(semente);
                        let Some(nome) = aperto_de_mao(&mut em, &id, cod, &senha, &estado2, &falhas2, aceitar_tudo)? else {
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
            _ => {}
        }
    }
}
