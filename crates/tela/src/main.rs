//! Silli — acesso remoto direto pela rede do ISP.
//!
//!   silli                       abre o app: mostra o código/senha DESTE PC e acessa outro por código
//!   silli instalar              (como Administrador) instala, abre no logon e mostra o código
//!   silli desinstalar
//!
//! Modos de teste (linha de comando):
//!   silli conectar <código> <senha> [--sem-janela]
//!   silli anfitriao                         só o lado acessado, no console
//!   silli compartilha <ip> [--monitor 0] [--mbps 20] [--fps 60] [--codec h264|hevc] [--fatias 6]
//!                          [--encoder auto|amf|nvenc|qsv|mf|x264] [--segundos N]   (direto, sem senha)
//!   silli latencia [--segundos N] [--encoder auto|amf|nvenc|qsv|mf|x264]
//!   silli mostra [--porta 47800] [--sem-janela]                                             (direto, sem senha)
//!
//! Na sessão: Ctrl+Alt+Enter = tela cheia · Ctrl+Alt+M = próximo monitor. Com a janela em foco,
//! todas as teclas vão pro outro PC.

mod anfitriao;
mod aperto;
mod captura_dxgi;
mod config;
mod entrada;
mod instalar;
mod latencia;
mod libav;
mod quadro;
mod recentes;
mod registro;
mod rtp;
mod util;
mod win;

use anfitriao::{CfgCaptura, EstadoAnfitriao};
use config::Config;
use eframe::egui;
use entrada::{le_ack, CanalEnvio, Ev, CMD_DESCONECTAR, CMD_MONITOR};
use libav::{Decodificador, Libav, Saida};
use quadro::{desembala, CabQuadro};
use rtp::Codec;
use silli_ponto::{formata_codigo, le_codigo, Msg};
use silli_transporte::emissor::Emissor;
use silli_transporte::receptor::{EventoRx, Receptor};
use silli_transporte::relogio::{agora_us, percentil, timer_fino};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::process::ExitCode;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use util::{abre, candidato_local, ms, num, opcao, resolve};

const PORTA: u16 = 47800;

fn main() -> ExitCode {
    timer_fino();
    win::dpi_real();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        None => app(),
        Some("instalar") => instalar::instalar(),
        Some("desinstalar") => instalar::desinstalar(),
        Some("latencia") => latencia::executa(&args[1..]),
        Some("compartilha") => compartilha(&args[1..]),
        Some("anfitriao") => anfitriao_console(&args[1..]),
        Some("mostra") => quem_ve(&args[1..], None),
        Some("conectar") => {
            let (Some(c), Some(s)) = (args.get(1).and_then(|c| le_codigo(c)), args.get(2)) else {
                eprintln!("uso: silli conectar <código de 9 dígitos> <senha> [--sem-janela]");
                return ExitCode::from(2);
            };
            quem_ve(&args[1..], Some((c, s.clone())))
        }
        _ => {
            eprintln!(
                "Silli — acesso remoto direto pela rede do ISP\n\n  \
                 silli                      abre o app (código deste PC + acessar outro)\n  \
                 silli instalar             instala (como Administrador)\n  \
                 silli desinstalar\n  \
                 silli latencia [--segundos N]  (mede captura, compressão, rede e decodificação)\n  \
                 silli conectar <código> <senha> [--sem-janela]\n  \
                 silli anfitriao | compartilha <ip> | mostra   (testes)"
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

/// Modo direto (sem código nem senha), pra teste: liga em quem está com `silli mostra`.
fn compartilha(args: &[String]) -> io::Result<()> {
    let alvo_txt = args.first().filter(|a| !a.starts_with("--")).ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "faltou o IP de quem vai ver"))?;
    let alvo = resolve(alvo_txt, PORTA).ok_or_else(|| io::Error::new(ErrorKind::NotFound, "IP inválido"))?;
    let mut cfg = CfgCaptura { fps: num(args, "--fps", 60)?, mbps: num(args, "--mbps", 20.0)?, fatias: num(args, "--fatias", 6)?, ..Default::default() };
    if opcao(args, "--codec") == Some("hevc") {
        cfg.codec = Codec::Hevc;
    }
    cfg.encoders = match opcao(args, "--encoder").unwrap_or("auto") {
        "amf" => vec!["amf"],
        "nvenc" => vec!["nvenc"],
        "qsv" => vec!["qsv"],
        "mf" => vec!["mf"],
        "x264" => vec!["x264"],
        _ => cfg.encoders,
    };
    let rede = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
    let em = Emissor::conecta(rede, alvo, anfitriao::config_emissor(cfg.mbps)).map_err(|e| io::Error::new(e.kind(), format!("{e} — o outro lado está com o Silli aberto?")))?;
    println!("silli → {alvo} conectado (sessão {:08x}) — modo DIRETO de teste: sem senha e sem criptografia", em.sessao);
    anfitriao::sessao(em, cfg, num(args, "--monitor", 0)?, num(args, "--segundos", 0.0)?, &std::sync::atomic::AtomicBool::new(false))
}

/// Lado acessado no console (testes). `--aceitar-tudo` aceita pedidos sem senha sem perguntar
/// (só pra teste automatizado — no app quem decide é a pessoa, na janela).
fn anfitriao_console(args: &[String]) -> io::Result<()> {
    let cfg = Config::carrega_ou_cria()?;
    let aceitar_tudo = args.iter().any(|a| a == "--aceitar-tudo");
    println!("Código deste PC: {}{}", formata_codigo(cfg.codigo), if aceitar_tudo { " · ACEITANDO PEDIDOS SEM SENHA SEM PERGUNTAR (teste, encerra sozinho em 2 min)" } else { "" });
    if aceitar_tudo {
        // Trava de segurança: esse modo nunca pode ficar esquecido rodando (05/11 ficou, num teste).
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(120));
            println!("--aceitar-tudo: 2 min — encerrando por segurança");
            std::process::exit(0);
        });
    }
    let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::default();
    anfitriao::roda(cfg, estado, CfgCaptura::default(), aceitar_tudo);
    Ok(())
}

/// O app de verdade: lado acessado registrado no ponto de encontro + janela pra acessar outro PC.
fn app() -> io::Result<()> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    unsafe {
        // Uma instância só (a do logon). Uma segunda só avisa.
        let _m = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\SilliApp"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                None,
                w!("O Silli já está aberto (procure a janela dele na barra de tarefas)."),
                w!("Silli"),
                windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION,
            );
            return Ok(());
        }
        std::mem::forget(_m);
        // Sem console aparecendo junto (aberto pela tarefa do logon ou pelo atalho).
        let _ = windows::Win32::System::Console::FreeConsole();
    }
    let cfg = Config::carrega_ou_cria()?;
    let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::default();
    let (cfg2, estado2) = (cfg.clone(), estado.clone());
    std::thread::spawn(move || anfitriao::roda(cfg2, estado2, CfgCaptura::default(), false));
    janela_quem_ve(PORTA, cfg, estado, None, true, true)
}

fn quem_ve(args: &[String], conectar: Option<(u32, String)>) -> io::Result<()> {
    let porta: u16 = num(args, "--porta", PORTA)?;
    let cfg = Config::carrega_ou_cria()?;
    // `mostra` (modo direto de teste) aceita sessão sem criptografia; `conectar` exige.
    let exige_cifra = conectar.is_some();
    if args.iter().any(|a| a == "--sem-janela") {
        let (c, tx_cmd, rede) = sobe_quem_ve(porta, &cfg, exige_cifra)?;
        if let Some((codigo, senha)) = conectar {
            let _ = tx_cmd.send(Cmd::Conectar { codigo, senha, lembrar: false });
        }
        let _ = c;
        return rede.join().unwrap_or_else(|_| Err(io::Error::other("a thread de rede caiu")));
    }
    let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::new(Mutex::new(EstadoAnfitriao { codigo: cfg.codigo, senha: cfg.senha.clone(), situacao: "(lado acessado desligado neste modo)".into(), ..Default::default() }));
    janela_quem_ve(porta, cfg, estado, conectar, exige_cifra, false)
}

// ---------------------------------------------------------------- quem vê: decodificação e rede

#[derive(Default)]
struct Painel {
    /// Última imagem decodificada, no tamanho original (a placa de vídeo faz a escala).
    imagem: Vec<egui::Color32>,
    w: usize,
    h: usize,
    nova: bool,
    monitor: u8,
    monitores: u8,
    /// Com quem está a sessão (None = tela inicial).
    par: Option<SocketAddr>,
    /// Números do último segundo, pra barra.
    status: String,
    /// Mensagem da tentativa de conexão ("procurando…", "senha incorreta"…).
    aviso: String,
}

#[derive(Default)]
struct Medidas {
    decodificar: Vec<u64>,
    quadros: u32,
    ignorados: u32,
}

#[derive(Default)]
struct Compartilhado {
    painel: Mutex<Painel>,
    medidas: Mutex<Medidas>,
    ctx: OnceLock<egui::Context>,
    recentes: Mutex<Vec<recentes::Recente>>,
}

impl Compartilhado {
    fn redesenha(&self) {
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }
    fn aviso(&self, s: impl Into<String>) {
        let s = s.into();
        println!("  {s}");
        self.painel.lock().unwrap().aviso = s;
        self.redesenha();
    }
}

enum ParaDecodificar {
    Quadro { cab: CabQuadro, dados: Vec<u8>, chegou: u64 },
    Reinicia,
}

enum Cmd {
    /// Senha vazia = pede pra pessoa do outro PC aceitar. `lembrar` = guardar a senha (DPAPI) nos recentes.
    Conectar { codigo: u32, senha: String, lembrar: bool },
    /// Sai da sessão (ou desiste da tentativa) aqui mesmo.
    Encerrar,
}

fn thread_decodificadora(lib: &'static Libav, rx: mpsc::Receiver<ParaDecodificar>, c: Arc<Compartilhado>) {
    let mut dec: Option<(Decodificador<'static>, Codec, bool)> = None;
    let mut img: Vec<egui::Color32> = Vec::new();
    while let Ok(primeira) = rx.recv() {
        let mut lote = vec![primeira];
        while let Ok(m) = rx.try_recv() {
            lote.push(m);
        }
        // Se atrasou, decodifica tudo (quadros P dependem dos anteriores) mas só converte o último.
        let ultimo = lote.iter().rposition(|m| matches!(m, ParaDecodificar::Quadro { .. }));
        for (i, m) in lote.into_iter().enumerate() {
            let ParaDecodificar::Quadro { cab, dados, chegou } = m else {
                dec = None;
                continue;
            };
            if dec.as_ref().is_none_or(|(_, cd, _)| *cd != cab.codec) {
                match Decodificador::novo(lib, cab.codec.formato_ffmpeg(), "rgba") {
                    Ok(d) => dec = Some((d, cab.codec, false)),
                    Err(e) => {
                        eprintln!("erro no decodificador: {e}");
                        continue;
                    }
                }
            }
            let (d, _, comecou) = dec.as_mut().unwrap();
            if !*comecou {
                if !cab.chave {
                    c.medidas.lock().unwrap().ignorados += 1;
                    continue;
                }
                *comecou = true;
            }
            let (lw, lh) = (cab.largura as usize, cab.altura as usize);
            img.resize(lw * lh, egui::Color32::BLACK);
            // Color32 são 4 bytes [r, g, b, a]: o decodificador escreve RGBA direto no buffer.
            let bytes = unsafe { std::slice::from_raw_parts_mut(img.as_mut_ptr() as *mut u8, img.len() * 4) };
            if let Saida::Imagem = d.alimenta(&dados, Some(i) == ultimo, bytes, lw, lh) {
                let agora = agora_us();
                {
                    let mut m = c.medidas.lock().unwrap();
                    m.decodificar.push(agora.saturating_sub(chegou));
                    m.quadros += 1;
                }
                let mut p = c.painel.lock().unwrap();
                std::mem::swap(&mut p.imagem, &mut img);
                (p.w, p.h, p.monitor, p.monitores, p.nova) = (lw, lh, cab.monitor, cab.monitores, true);
                drop(p);
                c.redesenha();
            }
        }
    }
}

struct Pendente {
    codigo: u32,
    senha: String,
    pedido: u32,
    desde: Instant,
    /// Identidade do PC (veio do ponto de encontro): confere a assinatura do desafio.
    chave_pc: Option<[u8; 32]>,
    /// Resposta já calculada pro desafio repetido (mesmo nonce → mesma resposta, mesmas chaves).
    cache: Option<([u8; 16], Vec<u8>)>,
    lembrar: bool,
    /// Nome do PC acessado (veio assinado no desafio) — vai pros recentes.
    nome_pc: Option<String>,
}

fn encerra_local(rx: &mut Receptor, c: &Compartilhado, tx_dec: &mpsc::Sender<ParaDecodificar>) {
    rx.encerra();
    let _ = tx_dec.send(ParaDecodificar::Reinicia);
    let mut p = c.painel.lock().unwrap();
    p.par = None;
    p.w = 0;
    drop(p);
    c.redesenha();
}

fn thread_rede(sock: UdpSocket, pontos: Vec<SocketAddr>, c: Arc<Compartilhado>, tx_dec: mpsc::Sender<ParaDecodificar>, rx_ev: mpsc::Receiver<Ev>, rx_cmd: mpsc::Receiver<Cmd>, exige_cifra: bool) -> io::Result<()> {
    let porta = sock.local_addr()?.port();
    let mut rx = Receptor::new(sock);
    let mut canal = CanalEnvio::default();
    let mut prox_print = u64::MAX;
    let (mut perdidos, mut eventos) = (0u32, 0u32);
    let mut pendente: Option<Pendente> = None;
    loop {
        // Pedido de conexão por código: pergunta ao ponto de encontro (pelo MESMO socket da sessão).
        while let Ok(cmd) = rx_cmd.try_recv() {
            match cmd {
                Cmd::Conectar { codigo, senha, lembrar } => {
                    if pontos.is_empty() {
                        c.aviso("nenhum ponto de encontro configurado");
                        continue;
                    }
                    let pedido = u32::from_le_bytes(config::aleatorio::<4>());
                    for p in &pontos {
                        let locais = candidato_local(*p, porta);
                        rx.envia_para(&Msg::Procura { codigo, pedido, locais }.bytes(), *p);
                    }
                    c.aviso(format!("procurando {}…", formata_codigo(codigo)));
                    pendente = Some(Pendente { codigo, senha, pedido, desde: Instant::now(), chave_pc: None, cache: None, lembrar, nome_pc: None });
                }
                Cmd::Encerrar => {
                    if rx.sessao.is_some() {
                        // avisa o outro lado (pelo canal confiável) e sai daqui na hora
                        canal.empurra(Ev::Controle { cmd: CMD_DESCONECTAR, arg: 0 });
                        if let Some(p) = canal.pacote(agora_us()) {
                            rx.envia_ao_par(&p);
                        }
                    }
                    pendente = None;
                    encerra_local(&mut rx, &c, &tx_dec);
                    c.aviso("");
                }
            }
        }
        if let Some(p) = &pendente {
            if rx.sessao.is_none() && p.desde.elapsed() > Duration::from_secs(12) {
                c.aviso(format!("{} não respondeu — ele está ligado e com o Silli aberto?", formata_codigo(p.codigo)));
                pendente = None;
            }
        }

        for ev in rx.passo(Duration::from_millis(1))? {
            match ev {
                EventoRx::Externo(_, b) => match Msg::le(&b) {
                    Some(Msg::Encontrado { pedido, situacao, chave, candidatos }) if pendente.as_ref().is_some_and(|p| p.pedido == pedido) => match situacao {
                        silli_ponto::OK => {
                            if chave != [0; 32] {
                                pendente.as_mut().unwrap().chave_pc = Some(chave);
                            }
                            c.aviso(format!("achei — chamando o PC ({} caminho(s))…", candidatos.len()))
                        }
                        silli_ponto::NAO_ENCONTRADO => {
                            c.aviso(format!("{} não está ligado (ou o código está errado)", formata_codigo(pendente.as_ref().unwrap().codigo)));
                            pendente = None;
                        }
                        _ => {
                            c.aviso("tentativas demais — espere um minuto");
                            pendente = None;
                        }
                    },
                    _ => {}
                },
                EventoRx::NovaSessao(de, id) => {
                    println!("\n[{de}] conectou (sessão {id:08x})");
                    println!("  {:>4} {:>5} {:>8} {:>6} {:>13} {:>13} {:>5} {:>7}", "t", "qps", "chegando", "fila", "quadro p50/95", "decod p50/95", "perd", "entrada");
                    let _ = tx_dec.send(ParaDecodificar::Reinicia);
                    canal = CanalEnvio::default();
                    while rx_ev.try_recv().is_ok() {} // nada de teclas da sessão anterior
                    prox_print = agora_us() + 1_000_000;
                    (perdidos, eventos) = (0, 0);
                    // Sessão que ninguém pediu (no modo seguro) não aparece: sem aperto de mão, sem imagem.
                    if pendente.is_some() || !exige_cifra {
                        let mut p = c.painel.lock().unwrap();
                        p.par = Some(de);
                        p.status = "conectando…".into();
                        drop(p);
                        c.redesenha();
                    }
                }
                EventoRx::Quadro(q) => {
                    if exige_cifra && !rx.cifrado() {
                        continue; // imagem sem criptografia não é mostrada
                    }
                    let Some((cab, dados)) = desembala(&q.dados) else { continue };
                    if cab.largura == 0 || cab.altura == 0 {
                        continue;
                    }
                    let _ = tx_dec.send(ParaDecodificar::Quadro { cab, dados: dados.to_vec(), chegou: q.completo_us });
                }
                EventoRx::Perdidos(n) => perdidos += n,
                EventoRx::Outro(b) => {
                    if let Some(s) = le_ack(&b) {
                        canal.confirma(s);
                    } else if let Some(d) = aperto::le_desafio(&b) {
                        // Desafio do PC acessado: confere a identidade dele e responde (senha ou pedido de aceite).
                        let Some(p) = pendente.as_mut() else { continue };
                        if let Some((nonce, pkt)) = &p.cache {
                            if *nonce == d.nonce {
                                let pkt = pkt.clone();
                                rx.envia_ao_par(&pkt);
                                continue;
                            }
                        }
                        match aperto::responde(&d, p.chave_pc, p.codigo, &p.senha, &aperto::meu_nome()) {
                            Ok((pkt, cifra)) => {
                                rx.prepara_cifra(cifra);
                                rx.envia_ao_par(&pkt);
                                let msg = if p.senha.trim().is_empty() { "pedindo pra pessoa do outro PC aceitar…" } else { "conferindo a senha…" };
                                p.cache = Some((d.nonce, pkt));
                                p.nome_pc = Some(d.nome()); // assinatura já conferida em `responde`
                                c.aviso(msg);
                            }
                            Err(m) => {
                                c.aviso(m);
                                pendente = None;
                                encerra_local(&mut rx, &c, &tx_dec);
                            }
                        }
                    } else if let Some(r) = aperto::le_resposta(&b) {
                        match r {
                            aperto::ACEITO => {
                                rx.confirma_cifra();
                                c.aviso("");
                                if let Some(p) = &pendente {
                                    let nome = p.nome_pc.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| formata_codigo(p.codigo));
                                    let senha = (p.lembrar && !p.senha.trim().is_empty()).then(|| p.senha.trim());
                                    recentes::lembra(&mut c.recentes.lock().unwrap(), p.codigo, &nome, senha);
                                }
                            }
                            aperto::AGUARDANDO => c.aviso(aperto::texto_resposta(r)),
                            _ => {
                                c.aviso(aperto::texto_resposta(r));
                                pendente = None;
                                encerra_local(&mut rx, &c, &tx_dec);
                            }
                        }
                    }
                }
                EventoRx::FimSessao(s) => {
                    println!("\n[{}] desconectou · {} quadros · {} salvos pelo FEC · {} perdidos", s.par, s.ok, s.recuperados, s.perdidos);
                    let _ = tx_dec.send(ParaDecodificar::Reinicia);
                    prox_print = u64::MAX;
                    if pendente.take().is_some() {
                        c.aviso("sessão encerrada");
                    }
                    let mut p = c.painel.lock().unwrap();
                    p.par = None;
                    p.w = 0;
                    drop(p);
                    c.redesenha();
                }
            }
        }
        // Mouse/teclado/comandos → outro PC (confiável, com repetição até confirmar).
        while let Ok(e) = rx_ev.try_recv() {
            if rx.sessao.is_some() {
                canal.empurra(e);
                eventos += 1;
            }
        }
        if let Some(p) = canal.pacote(agora_us()) {
            rx.envia_ao_par(&p);
        }

        let agora = agora_us();
        if agora >= prox_print {
            if let Some(s) = rx.sessao.as_mut() {
                prox_print += 1_000_000;
                s.filas.sort_unstable();
                s.atrasos.sort_unstable();
                let mut m = c.medidas.lock().unwrap();
                m.decodificar.sort_unstable();
                println!(
                    "  {:>3}s {:>5} {:>6.1}Mb {:>4}ms {:>5}/{:<5}ms {:>5}/{:<5}ms {:>5} {:>7}",
                    (agora - s.inicio) / 1_000_000,
                    m.quadros,
                    s.bytes_janela as f64 * 8.0 / 1e6,
                    ms(percentil(&s.filas, 0.5)),
                    ms(percentil(&s.atrasos, 0.5)),
                    ms(percentil(&s.atrasos, 0.95)),
                    ms(percentil(&m.decodificar, 0.5)),
                    ms(percentil(&m.decodificar, 0.95)),
                    perdidos,
                    eventos
                );
                if m.ignorados > 0 {
                    println!("        ({} quadros ignorados esperando o primeiro quadro-chave)", m.ignorados);
                    m.ignorados = 0;
                }
                c.painel.lock().unwrap().status = format!(
                    "{} qps · {:.1} Mbps · rede {} ms · decodificar {} ms · perdidos {}",
                    m.quadros,
                    s.bytes_janela as f64 * 8.0 / 1e6,
                    ms(percentil(&s.atrasos, 0.5)),
                    ms(percentil(&m.decodificar, 0.5)),
                    perdidos
                );
                m.decodificar.clear();
                m.quadros = 0;
                s.filas.clear();
                s.atrasos.clear();
                s.bytes_janela = 0;
                eventos = 0;
                drop(m);
                c.redesenha();
            }
        }
    }
}

type Rede = std::thread::JoinHandle<io::Result<()>>;

fn sobe_quem_ve(porta: u16, cfg: &Config, exige_cifra: bool) -> io::Result<(Arc<Compartilhado>, mpsc::Sender<Cmd>, Rede)> {
    let (c, tx_ev, tx_cmd, rede) = sobe_quem_ve_com_ev(porta, cfg, exige_cifra)?;
    drop(tx_ev);
    Ok((c, tx_cmd, rede))
}

fn sobe_quem_ve_com_ev(porta: u16, cfg: &Config, exige_cifra: bool) -> io::Result<(Arc<Compartilhado>, mpsc::Sender<Ev>, mpsc::Sender<Cmd>, Rede)> {
    let lib: &'static Libav = Box::leak(Box::new(Libav::carrega().map_err(io::Error::other)?));
    let sock = abre(SocketAddr::from(([0, 0, 0, 0], porta)), 16 << 20, 1 << 20).map_err(|e| io::Error::new(e.kind(), format!("porta UDP {porta}: {e} (outro Silli aberto?)")))?;
    println!("silli: recebendo em UDP {porta} (decodificador: {})", lib.pasta.display());
    let pontos: Vec<SocketAddr> = cfg.pontos.iter().filter_map(|p| resolve(p, silli_ponto::PORTA_PADRAO)).collect();
    let c: Arc<Compartilhado> = Arc::default();
    *c.recentes.lock().unwrap() = recentes::carrega();
    let (tx_dec, rx_dec) = mpsc::channel::<ParaDecodificar>();
    let c_dec = c.clone();
    std::thread::spawn(move || thread_decodificadora(lib, rx_dec, c_dec));
    let (tx_ev, rx_ev) = mpsc::channel::<Ev>();
    let (tx_cmd, rx_cmd) = mpsc::channel::<Cmd>();
    let c_rede = c.clone();
    let rede = std::thread::spawn(move || thread_rede(sock, pontos, c_rede, tx_dec, rx_ev, rx_cmd, exige_cifra));
    Ok((c, tx_ev, tx_cmd, rede))
}

/// `fecha_minimiza`: no app de verdade, o X só minimiza — fechar derrubaria o acesso a este PC.
fn janela_quem_ve(porta: u16, cfg: Config, estado: Arc<Mutex<EstadoAnfitriao>>, conectar: Option<(u32, String)>, exige_cifra: bool, fecha_minimiza: bool) -> io::Result<()> {
    let (c, tx_ev, tx_cmd, _rede) = sobe_quem_ve_com_ev(porta, &cfg, exige_cifra)?;
    if let Some((codigo, senha)) = conectar {
        let _ = tx_cmd.send(Cmd::Conectar { codigo, senha, lembrar: false });
    }
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Silli").with_inner_size([1280.0, 760.0]),
        // Sem vsync: a imagem vai pra tela assim que fica pronta (vsync seguraria até 1 quadro).
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        ..Default::default()
    };
    let c_app = c.clone();
    eframe::run_native(
        "Silli",
        opcoes,
        Box::new(move |cc| {
            let _ = c_app.ctx.set(cc.egui_ctx.clone());
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    win::define_janela(w.hwnd.get());
                }
            }
            let ctx = cc.egui_ctx.clone();
            if let Err(e) = win::instala_gancho(tx_ev.clone(), move || ctx.request_repaint()) {
                eprintln!("aviso: sem gancho de teclado ({e}) — teclas não vão pro outro PC");
            }
            // A tela inicial mostra o estado do lado acessado: redesenha de tempos em tempos.
            let ctx2 = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                ctx2.request_repaint();
            });
            Ok(Box::new(AppSilli::new(c_app, tx_ev, tx_cmd, estado, fecha_minimiza)))
        }),
    )
    .map_err(|e| io::Error::other(format!("janela: {e}")))
}

// ---------------------------------------------------------------- janela

struct AppSilli {
    c: Arc<Compartilhado>,
    tx_ev: mpsc::Sender<Ev>,
    tx_cmd: mpsc::Sender<Cmd>,
    estado: Arc<Mutex<EstadoAnfitriao>>,
    campo_codigo: String,
    campo_senha: String,
    textura: Option<egui::TextureHandle>,
    origem: (usize, usize),
    rect_imagem: Option<egui::Rect>,
    tela_cheia: bool,
    /// Até quando (s) a barra flutuante fica visível (tela cheia).
    barra_ate: f64,
    botoes: [bool; 3],
    ultima_pos: Option<(u16, u16)>,
    tinha_foco: bool,
    fecha_minimiza: bool,
    sair: bool,
    /// Último pedido de aceite que já trouxe a janela pra frente.
    pedido_visto: u64,
    lembrar_senha: bool,
}

impl AppSilli {
    fn new(c: Arc<Compartilhado>, tx_ev: mpsc::Sender<Ev>, tx_cmd: mpsc::Sender<Cmd>, estado: Arc<Mutex<EstadoAnfitriao>>, fecha_minimiza: bool) -> Self {
        Self {
            c,
            tx_ev,
            tx_cmd,
            estado,
            fecha_minimiza,
            sair: false,
            pedido_visto: 0,
            lembrar_senha: false,
            campo_codigo: String::new(),
            campo_senha: String::new(),
            textura: None,
            origem: (0, 0),
            rect_imagem: None,
            tela_cheia: false,
            barra_ate: 0.0,
            botoes: [false; 3],
            ultima_pos: None,
            tinha_foco: false,
        }
    }

    fn alterna_tela_cheia(&mut self, ctx: &egui::Context) {
        self.tela_cheia = !self.tela_cheia;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.tela_cheia));
        self.barra_ate = ctx.input(|i| i.time) + 2.0;
    }

    fn manda(&self, e: Ev) {
        let _ = self.tx_ev.send(e);
    }

    /// Barra da sessão (a mesma na janela e na tela cheia).
    fn barra(&mut self, ui: &mut egui::Ui, monitor: u8, monitores: u8, par: SocketAddr, status: &str) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Silli · {par}")).strong());
            ui.separator();
            let rotulo = if self.tela_cheia { "Sair da tela cheia" } else { "Tela cheia" };
            if ui.button(rotulo).on_hover_text("Ctrl+Alt+Enter").clicked() {
                let ctx = ui.ctx().clone();
                self.alterna_tela_cheia(&ctx);
            }
            if monitores > 1 {
                ui.separator();
                for i in 0..monitores {
                    if ui.selectable_label(i == monitor, format!("Monitor {}", i + 1)).on_hover_text("Ctrl+Alt+M = próximo").clicked() && i != monitor {
                        self.manda(Ev::Controle { cmd: CMD_MONITOR, arg: i as u16 });
                    }
                }
            }
            ui.separator();
            if ui.button("Desconectar").clicked() {
                let _ = self.tx_cmd.send(Cmd::Encerrar);
            }
            ui.separator();
            ui.label(egui::RichText::new(status).small().weak());
        });
    }

    /// Alguém pediu pra entrar sem senha: pergunta (e traz a janela pra frente, uma vez por pedido).
    fn pedido_de_acesso(&mut self, ctx: &egui::Context) {
        let pedido = self.estado.lock().ok().and_then(|e| e.pedido.clone());
        let Some(p) = pedido else { return };
        if self.pedido_visto != p.id {
            self.pedido_visto = p.id;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
        }
        let mut decisao = None;
        egui::Modal::new(egui::Id::unique("pedido_de_acesso")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Pedido de acesso");
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&p.nome).strong().size(18.0));
            ui.label(egui::RichText::new(format!("de {}", p.de)).weak());
            ui.add_space(8.0);
            ui.label("quer VER e CONTROLAR este computador.");
            ui.label(egui::RichText::new("Só aceite se você sabe quem é. Sem resposta em 30 s, o pedido é recusado.").small().weak());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new("  Aceitar  ").strong()).clicked() {
                    decisao = Some(true);
                }
                if ui.button("  Recusar  ").clicked() {
                    decisao = Some(false);
                }
            });
        });
        if let Some(d) = decisao {
            if let Ok(mut e) = self.estado.lock() {
                e.decisao = Some((p.id, d));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    /// Tela inicial: o código deste PC e o formulário pra acessar outro.
    fn tela_inicial(&mut self, ui: &mut egui::Ui, aviso: &str) {
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.heading(egui::RichText::new("Silli").size(32.0));
                ui.label(egui::RichText::new("acesso remoto direto pela rede").weak());
            });
            if let Some((de, nome)) = &est.em_sessao {
                ui.add_space(14.0);
                egui::Frame::group(ui.style()).fill(egui::Color32::from_rgb(90, 30, 30)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("●  {nome} ({de}) está acessando este PC agora")).strong().color(egui::Color32::WHITE));
                        if ui.button("Encerrar acesso").clicked() {
                            est.encerrar.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    });
                });
            }
            ui.add_space(30.0);
            ui.columns(2, |col| {
                col[0].group(|ui| {
                    ui.set_min_height(200.0);
                    ui.label(egui::RichText::new("ESTE PC").small().weak());
                    ui.add_space(6.0);
                    ui.label("Código");
                    ui.label(egui::RichText::new(if est.codigo > 0 { formata_codigo(est.codigo) } else { "…".into() }).size(34.0).strong().monospace());
                    ui.add_space(6.0);
                    ui.label("Senha de acesso");
                    ui.label(egui::RichText::new(&est.senha).size(20.0).monospace());
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(&est.situacao).small().weak());
                });
                col[1].group(|ui| {
                    ui.set_min_height(200.0);
                    ui.label(egui::RichText::new("ACESSAR OUTRO PC").small().weak());
                    ui.add_space(6.0);
                    ui.label("Código do outro PC");
                    let r1 = ui.add(egui::TextEdit::singleline(&mut self.campo_codigo).hint_text("123 456 789").font(egui::TextStyle::Monospace).desired_width(220.0));
                    ui.add_space(4.0);
                    ui.label("Senha (opcional)");
                    let r2 = ui.add(egui::TextEdit::singleline(&mut self.campo_senha).password(true).hint_text("em branco = pedir pra aceitarem").desired_width(220.0));
                    ui.checkbox(&mut self.lembrar_senha, "lembrar a senha neste PC").on_hover_text("Guardada protegida pelo Windows (DPAPI): só o seu usuário, neste PC, consegue usar.");
                    ui.add_space(6.0);
                    let enter = (r1.lost_focus() || r2.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let codigo = le_codigo(&self.campo_codigo);
                    let pode = codigo.is_some();
                    if (ui.add_enabled(pode, egui::Button::new("  Conectar  ")).clicked() || (enter && pode)) && codigo.is_some() {
                        let _ = self.tx_cmd.send(Cmd::Conectar { codigo: codigo.unwrap(), senha: self.campo_senha.trim().to_string(), lembrar: self.lembrar_senha });
                    }
                    ui.add_space(8.0);
                    if !aviso.is_empty() {
                        ui.label(egui::RichText::new(aviso).weak());
                    }
                });
            });

            // ---- conexões recentes
            let lista = self.c.recentes.lock().map(|l| l.clone()).unwrap_or_default();
            if !lista.is_empty() {
                ui.add_space(16.0);
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new("RECENTES").small().weak());
                    ui.add_space(4.0);
                    let mut conectar: Option<recentes::Recente> = None;
                    let mut esquecer: Option<u32> = None;
                    egui::Grid::new("recentes").num_columns(4).spacing([18.0, 6.0]).show(ui, |ui| {
                        for r in &lista {
                            ui.label(egui::RichText::new(&r.nome).strong());
                            ui.label(egui::RichText::new(format!("{} · {}", formata_codigo(r.codigo), recentes::ha_quanto(r.quando))).weak().monospace());
                            ui.label(if r.senha.is_some() { "senha salva" } else { "pede aceite" });
                            ui.horizontal(|ui| {
                                if ui.button("Conectar").clicked() {
                                    conectar = Some(r.clone());
                                }
                                if ui.small_button("esquecer").on_hover_text("Tira da lista (e apaga a senha salva)").clicked() {
                                    esquecer = Some(r.codigo);
                                }
                            });
                            ui.end_row();
                        }
                    });
                    if let Some(r) = conectar {
                        self.campo_codigo = formata_codigo(r.codigo);
                        self.campo_senha.clear();
                        let lembrar = r.senha.is_some();
                        let _ = self.tx_cmd.send(Cmd::Conectar { codigo: r.codigo, senha: r.senha.unwrap_or_default(), lembrar });
                    }
                    if let Some(c) = esquecer {
                        if let Ok(mut l) = self.c.recentes.lock() {
                            recentes::esquece(&mut l, c);
                        }
                    }
                });
            }
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Na sessão: Ctrl+Alt+Enter = tela cheia · Ctrl+Alt+M = próximo monitor · com a janela em foco, todas as teclas vão pro outro PC").small().weak());
                ui.label(egui::RichText::new("Sessões criptografadas (X25519 + ChaCha20-Poly1305) · acessos registrados em %APPDATA%\\Silli\\acessos.log").small().weak());
                if self.fecha_minimiza {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Fechar a janela só minimiza: o Silli continua recebendo acesso.").small().weak());
                    if ui.small_button("Sair do Silli (este PC fica inacessível)").clicked() {
                        self.sair = true;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            });
        });
    }

    /// Mouse da janela → outro PC (o teclado vai direto pelo gancho).
    fn entrada(&mut self, ctx: &egui::Context, barra: Option<egui::Rect>, ativo: bool) {
        let foco = win::janela_em_foco();
        if !ativo || !foco {
            if self.tinha_foco {
                win::solta_tudo();
                for i in 0..3 {
                    if self.botoes[i] {
                        self.botoes[i] = false;
                        win::marca_botao(i as u8, false);
                        self.manda(Ev::Botao { botao: i as u8, desce: false });
                    }
                }
            }
            self.tinha_foco = false;
            return;
        }
        self.tinha_foco = true;
        let (Some(r), (ow, oh)) = (self.rect_imagem, self.origem) else { return };
        if ow == 0 {
            return;
        }
        let (pos, baixo, rodas) = ctx.input(|i| {
            let rodas: Vec<(egui::MouseWheelUnit, egui::Vec2)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some((*unit, *delta)),
                    _ => None,
                })
                .collect();
            let b = [egui::PointerButton::Primary, egui::PointerButton::Secondary, egui::PointerButton::Middle].map(|b| i.pointer.button_down(b));
            (i.pointer.latest_pos(), b, rodas)
        });
        let dentro = pos.is_some_and(|p| r.contains(p) && !barra.is_some_and(|b| b.contains(p)));
        if let (Some(p), true) = (pos, dentro) {
            let fx = ((p.x - r.min.x) / r.width()).clamp(0.0, 0.9999);
            let fy = ((p.y - r.min.y) / r.height()).clamp(0.0, 0.9999);
            let xy = ((fx * ow as f32) as u16, (fy * oh as f32) as u16);
            if self.ultima_pos != Some(xy) {
                self.ultima_pos = Some(xy);
                self.manda(Ev::Move { x: xy.0, y: xy.1 });
            }
        }
        for i in 0..3 {
            if baixo[i] != self.botoes[i] {
                if baixo[i] && !dentro {
                    continue; // clique que começou fora da imagem (na barra) não vai pro outro lado
                }
                self.botoes[i] = baixo[i];
                win::marca_botao(i as u8, baixo[i]);
                self.manda(Ev::Botao { botao: i as u8, desce: baixo[i] });
            }
        }
        if dentro {
            for (unit, d) in rodas {
                let f = match unit {
                    egui::MouseWheelUnit::Line => 120.0,
                    egui::MouseWheelUnit::Point => 120.0 / 50.0,
                    egui::MouseWheelUnit::Page => 360.0,
                };
                let (dx, dy) = ((d.x * f).round() as i16, (d.y * f).round() as i16);
                if dx != 0 || dy != 0 {
                    self.manda(Ev::Roda { dy, dx });
                }
            }
        }
    }
}

impl eframe::App for AppSilli {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // O X só minimiza no app de verdade (fechar deixaria este PC inacessível).
        if self.fecha_minimiza && !self.sair && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.pedido_de_acesso(&ctx);
        if win::pediu_tela_cheia() {
            self.alterna_tela_cheia(&ctx);
        }

        let (monitor, monitores, par, status, aviso) = {
            let mut p = self.c.painel.lock().unwrap();
            if p.nova && p.w > 0 {
                p.nova = false;
                let (w, h) = (p.w, p.h);
                let img = std::mem::take(&mut p.imagem);
                drop(p);
                self.origem = (w, h);
                let ci = egui::ColorImage::new([w, h], img);
                // Mipmap: quando a janela é menor que a tela de origem, a redução fica suave.
                let op = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                match &mut self.textura {
                    Some(t) => t.set(ci, op),
                    None => self.textura = Some(ctx.load_texture("tela", ci, op)),
                }
                p = self.c.painel.lock().unwrap();
            }
            if p.par.is_none() {
                self.textura = None;
            }
            (p.monitor, p.monitores, p.par, p.status.clone(), p.aviso.clone())
        };
        win::captura(par.is_some());
        if win::pediu_monitor() && par.is_some() && monitores > 1 {
            self.manda(Ev::Controle { cmd: CMD_MONITOR, arg: ((monitor + 1) % monitores) as u16 });
        }

        let Some(par) = par else {
            if self.tela_cheia {
                self.alterna_tela_cheia(&ctx);
            }
            self.tela_inicial(ui, &aviso);
            return;
        };

        let agora = ctx.input(|i| i.time);
        let ponteiro = ctx.input(|i| i.pointer.latest_pos());
        let mut barra_rect: Option<egui::Rect> = None;
        if !self.tela_cheia {
            let r = egui::Panel::top("barra").show(ui, |ui| self.barra(ui, monitor, monitores, par, &status));
            barra_rect = Some(r.response.rect);
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ui, |ui| {
            let area = ui.max_rect();
            match &self.textura {
                Some(t) => {
                    let (ow, oh) = (self.origem.0 as f32, self.origem.1 as f32);
                    let e = (area.width() / ow).min(area.height() / oh);
                    let r = egui::Rect::from_center_size(area.center(), egui::vec2((ow * e).round(), (oh * e).round()));
                    ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    self.rect_imagem = Some(r);
                }
                None => {
                    self.rect_imagem = None;
                    let txt = if aviso.is_empty() { "Recebendo a primeira imagem…".to_string() } else { aviso.clone() };
                    ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(18.0), egui::Color32::GRAY);
                }
            }
        });
        if self.tela_cheia {
            // Barra flutuante: aparece quando o mouse encosta no topo, some 2 s depois de sair dela.
            if ponteiro.is_some_and(|p| p.y <= 4.0) {
                self.barra_ate = agora + 2.0;
            }
            if agora < self.barra_ate {
                let r = egui::Area::new(egui::Id::unique("barra_flutuante"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 0.0))
                    .show(&ctx, |ui| egui::Frame::popup(ui.style()).show(ui, |ui| self.barra(ui, monitor, monitores, par, &status)));
                let rect = r.response.rect;
                if ponteiro.is_some_and(|p| rect.expand(8.0).contains(p)) {
                    self.barra_ate = agora + 2.0;
                }
                barra_rect = Some(rect);
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        self.entrada(&ctx, barra_rect, true);
    }
}
