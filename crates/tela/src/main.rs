//! Silli — acesso remoto direto pela rede do ISP.
//!
//!   silli                       abre o app: mostra o código/senha DESTE PC e acessa outro por código
//!   silli instalar              (como Administrador) instala, abre no logon e mostra o código
//!   silli desinstalar
//!
//! Modos de teste (linha de comando):
//!   silli conectar <código> <senha> [--sem-janela]
//!   silli anfitriao                         só o lado acessado, no console
//!   silli compartilha <ip> [--monitor 0] [--mbps 20] [--fps 60] [--codec h264] [--fatias 6]
//!                          [--encoder auto|mf|openh264] [--segundos N]   (direto, sem senha)
//!   silli latencia [--segundos N] [--encoder auto|mf|mf-cpu|openh264]
//!   silli mostra [--porta 47800] [--sem-janela]                                             (direto, sem senha)
//!
//! Na sessão: Ctrl+Alt+Enter = tela cheia · Ctrl+Alt+M = próximo monitor · Ctrl+Alt+L = capturar/soltar mouse.
//! Com a janela em foco, as teclas vão pro outro PC.

mod anfitriao;
mod aperto;
mod atualizador;
mod audio;
mod captura_dxgi;
mod clipboard;
mod codec;
mod conexoes;
mod config;
// Compartilhado com o celular (crates/movel): aqui só se usa a metade do PC.
#[allow(dead_code)]
mod controle;
mod dialog;
mod entrada;
mod firewall;
mod instalar;
mod lan;
mod latencia;
mod libav;
mod manete;
mod nv12_gl;
mod papel;
mod quadro;
mod qualidade;
mod recentes;
mod registro;
mod rtp;
mod servico;
mod social;
mod telas;
mod tema;
mod transferencia;
mod util;
mod video_host;
mod win;

use anfitriao::{CfgCaptura, EstadoAnfitriao};
use codec::{CodecRuntime, Decodificador, Saida};
use config::Config;
use eframe::egui;
use entrada::{
    le_ack, CanalEnvio, Ev, CMD_AUDIO, CMD_CTRL_ALT_DEL, CMD_DESCONECTAR, CMD_DIAGNOSTICO_ENTRADA,
    CMD_MONITOR, CMD_QUALIDADE,
};
use quadro::{desembala, CabQuadro};
use rtp::Codec;
use silli_ponto::{formata_codigo, le_codigo, Msg};
use silli_transporte::emissor::Emissor;
use silli_transporte::receptor::{EventoRx, Receptor};
use silli_transporte::relogio::{agora_us, percentil, timer_fino};
use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use util::{abre, candidato_local, ms, num, opcao, resolve};

const PORTA: u16 = 47800;
const TITULO_APP: &str = "silli 0.1.0 - Build 27";
const VERSAO: &str = "Versão 0.1.0 · Build\u{a0}27";

fn main() -> ExitCode {
    timer_fino();
    win::dpi_real();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        None => app(),
        Some("instalar") => instalar::instalar(),
        Some("desinstalar") => instalar::desinstalar(),
        Some("firewall") => instalar::configura_firewall(args.get(1).map(String::as_str)),
        Some("firewall-remover") => instalar::remove_firewall(),
        Some("servico") => servico::executa(),
        Some("agente-sistema") => servico::agente(),
        Some("servico-parar") => servico::para(false),
        Some("servico-remover") => servico::para(true),
        Some("diagnostico-servico") => diagnostico_servico(&args[1..]),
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
        #[cfg(debug_assertions)]
        Some("conectar-salvo") => {
            let Some(codigo) = args.get(1).and_then(|c| le_codigo(c)) else {
                eprintln!("uso: silli conectar-salvo <código salvo neste usuário> [--porta PORTA]");
                return ExitCode::from(2);
            };
            let senha = recentes::carrega()
                .into_iter()
                .find(|r| r.codigo == codigo)
                .and_then(|r| r.senha)
                .ok_or_else(|| {
                    io::Error::new(
                        ErrorKind::NotFound,
                        "conexão salva ou senha protegida indisponível",
                    )
                });
            match senha {
                Ok(senha) => quem_ve(&args[2..], Some((codigo, senha))),
                Err(e) => Err(e),
            }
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
    let alvo_txt = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "faltou o IP de quem vai ver"))?;
    let alvo = resolve(alvo_txt, PORTA)
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "IP inválido"))?;
    let mut cfg = CfgCaptura {
        fps: num(args, "--fps", 60)?,
        mbps: num(args, "--mbps", 20.0)?,
        fatias: num(args, "--fatias", 6)?,
        ..Default::default()
    };
    if opcao(args, "--codec").is_some_and(|c| c != "h264") {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "o encoder embutido aceita somente --codec h264",
        ));
    }
    match opcao(args, "--encoder").unwrap_or("auto") {
        "auto" => cfg.encoders = vec!["mf-d3d11", "mf", "openh264"],
        "mf" => cfg.encoders = vec!["mf-d3d11", "mf"],
        "openh264" => cfg.encoders = vec!["openh264"],
        _ => {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "--encoder aceita auto, mf ou openh264",
            ))
        }
    }
    let rede = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
    let em = Emissor::conecta(rede, alvo, anfitriao::config_emissor(cfg.mbps)).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("{e} — o outro lado está com o Silli aberto?"),
        )
    })?;
    println!("silli → {alvo} conectado (sessão {:08x}) — modo DIRETO de teste: sem senha e sem criptografia", em.sessao);
    anfitriao::sessao(
        em,
        cfg,
        num(args, "--monitor", 0)?,
        num(args, "--segundos", 0.0)?,
        &std::sync::atomic::AtomicBool::new(false),
        None,
    )
}

/// Lado acessado no console (testes). `--aceitar-tudo` aceita pedidos sem senha sem perguntar
/// (só pra teste automatizado — no app quem decide é a pessoa, na janela).
fn anfitriao_console(args: &[String]) -> io::Result<()> {
    let cfg = Config::carrega_ou_cria()?;
    let aceitar_tudo = args.iter().any(|a| a == "--aceitar-tudo");
    println!(
        "Código deste PC: {}{}",
        formata_codigo(cfg.codigo),
        if aceitar_tudo {
            " · ACEITANDO PEDIDOS SEM SENHA SEM PERGUNTAR (teste, encerra sozinho em 2 min)"
        } else {
            ""
        }
    );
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
    let com_servico = servico::instalado();
    if com_servico {
        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
            let exe = std::env::current_exe()?;
            use std::os::windows::ffi::OsStrExt;
            let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
            let result = unsafe {
                windows::Win32::UI::Shell::ShellExecuteW(
                    None,
                    w!("runas"),
                    windows::core::PCWSTR(path.as_ptr()),
                    None,
                    None,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
                )
            };
            if result.0 as isize <= 32 {
                return Err(io::Error::other(
                    "a janela do Silli precisa de elevação para controlar o serviço",
                ));
            }
            return Ok(());
        }
        servico::inicia()?;
        servico::seleciona_config_sistema();
    }
    unsafe {
        // Uma instância só (a do logon). Uma segunda só avisa.
        let _m = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\SilliApp"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                None,
                w!("O silli já está aberto (procure a janela dele na barra de tarefas)."),
                w!("silli"),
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
    papel::vigia(estado.clone());
    if com_servico {
        servico::espelha(estado2);
    } else {
        std::thread::spawn(move || anfitriao::roda(cfg2, estado2, CfgCaptura::default(), false));
    }
    janela_quem_ve(PORTA, cfg, estado, None, true, true)
}

/// Local admin diagnostic: uses the protected machine configuration, without putting
/// the access password in process arguments, stdout or a generated script.
fn diagnostico_servico(args: &[String]) -> io::Result<()> {
    use std::sync::atomic::Ordering;
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "execute o diagnóstico do serviço como administrador",
        ));
    }
    servico::seleciona_config_sistema();
    let cfg = Config::carrega_ou_cria()?;
    let state =
        servico::consulta().ok_or_else(|| io::Error::other("IPC do serviço indisponível"))?;
    if state.em_sessao.is_some() {
        return Err(io::Error::other(
            "há uma sessão ativa; encerre antes do diagnóstico",
        ));
    }
    let seconds: f64 = num(args, "--segundos", 12.0)?;
    if !(3.0..=120.0).contains(&seconds) {
        return Err(io::Error::other("diagnóstico aceita de 3 a 120 segundos"));
    }
    let (c, _events, cmd, _network) = sobe_quem_ve_com_ev(0, &cfg, true)?;
    if args.iter().any(|s| s == "--audio") {
        let _ = cmd.send(Cmd::Audio(audio::Settings {
            ouvir: true,
            silenciar: true,
            volume: 0.0,
        }));
    }
    let _ = cmd.send(Cmd::Conectar {
        codigo: state.codigo,
        senha: state.senha,
        lembrar: false,
    });
    let begin = Instant::now();
    let mut report = Instant::now();
    let mut had_video = false;
    let mut lost = false;
    while begin.elapsed().as_secs_f64() < seconds {
        if report.elapsed() >= Duration::from_secs(1) {
            let count = c.total_quadros.load(Ordering::Relaxed);
            let p = c.painel.lock().unwrap();
            if count > 0 {
                had_video = true;
                if p.par.is_none() {
                    lost = true;
                }
            }
            println!(
                "diagnóstico: {}s, {} quadros cifrados, {} pacotes de áudio, sessão {}",
                begin.elapsed().as_secs(),
                count,
                c.total_audio.load(Ordering::Relaxed),
                if p.par.is_some() { "aberta" } else { "fechada" }
            );
            report = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = cmd.send(Cmd::Encerrar);
    std::thread::sleep(Duration::from_millis(300));
    if !had_video || lost {
        return Err(io::Error::other(
            "diagnóstico não manteve a sessão com vídeo",
        ));
    }
    if args.iter().any(|s| s == "--audio") && c.total_audio.load(Ordering::Relaxed) < 50 {
        return Err(io::Error::other("diagnóstico não recebeu áudio suficiente"));
    }
    println!("diagnóstico concluído: sessão cifrada com vídeo, sem queda observada");
    Ok(())
}

fn quem_ve(args: &[String], conectar: Option<(u32, String)>) -> io::Result<()> {
    let porta: u16 = num(args, "--porta", PORTA)?;
    let cfg = Config::carrega_ou_cria()?;
    // `mostra` (modo direto de teste) aceita sessão sem criptografia; `conectar` exige.
    let exige_cifra = conectar.is_some();
    if args.iter().any(|a| a == "--sem-janela") {
        let (c, tx_cmd, rede) = sobe_quem_ve(porta, &cfg, exige_cifra)?;
        if let Some((codigo, senha)) = conectar {
            let _ = tx_cmd.send(Cmd::Conectar {
                codigo,
                senha,
                lembrar: false,
            });
        }
        let _ = c;
        return rede
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("a thread de rede caiu")));
    }
    let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::new(Mutex::new(EstadoAnfitriao {
        codigo: cfg.codigo,
        senha: cfg.senha.clone(),
        senha_configurada: !cfg.senha.trim().is_empty(),
        situacao: "(lado acessado desligado neste modo)".into(),
        ..Default::default()
    }));
    janela_quem_ve(porta, cfg, estado, conectar, exige_cifra, false)
}

// ---------------------------------------------------------------- quem vê: decodificação e rede

/// Como está a conexão, do jeito que a tela inicial mostra.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tentativa {
    #[default]
    Parada,
    Conectando,
    /// Não conectou; o motivo está em `aviso`.
    Falhou,
    /// Estava conectado e o outro PC parou de responder.
    Interrompida,
}

#[derive(Default)]
struct Painel {
    tentativa: Tentativa,
    monitor: u8,
    monitores: u8,
    /// Com quem está a sessão (None = tela inicial).
    par: Option<SocketAddr>,
    autenticada: bool,
    /// Números do último segundo, pra barra.
    status: String,
    /// Mensagem da tentativa de conexão ("procurando…", "senha incorreta"…).
    aviso: String,
    audio: String,
    telemetria_host: String,
    telemetria_entrada: String,
    video: String,
    /// Código do PC da sessão (None nos modos de teste, sem código).
    codigo: Option<u32>,
    /// Qualidade escolhida e a última que o PC confirmou (None = ainda não confirmou nenhuma).
    qualidade: u8,
    qualidade_confirmada: Option<u8>,
    qualidade_pedida: Option<Instant>,
}

impl Painel {
    /// Acompanha o que a rede está fazendo. true = a tela precisa mudar.
    fn acompanha(&mut self, pendente: bool) -> bool {
        let nova = match self.tentativa {
            _ if self.autenticada => Tentativa::Parada,
            _ if pendente => Tentativa::Conectando,
            Tentativa::Conectando => Tentativa::Falhou,
            outra => outra,
        };
        std::mem::replace(&mut self.tentativa, nova) != nova
    }

    /// A sessão caiu sem ninguém encerrar.
    fn caiu(&mut self) {
        if self.autenticada {
            self.autenticada = false;
            self.tentativa = Tentativa::Interrompida;
        }
    }

    /// Começo da sessão: nada confirmado ainda.
    fn pede_qualidade(&mut self, codigo: Option<u32>, n: u8) {
        self.codigo = codigo;
        self.qualidade_confirmada = None;
        self.troca_qualidade(n);
    }

    fn troca_qualidade(&mut self, n: u8) {
        self.qualidade = n;
        self.qualidade_pedida = Some(Instant::now());
    }
}

#[derive(Default)]
struct Medidas {
    decodificar: Vec<u64>,
    fila: Vec<u64>,
    quadros: u32,
    ignorados: u32,
    decoder_d3d11: bool,
}

#[derive(Default)]
struct Compartilhado {
    decoder_cpu: std::sync::atomic::AtomicBool,
    total_quadros: std::sync::atomic::AtomicU64,
    total_audio: std::sync::atomic::AtomicU64,
    painel: Mutex<Painel>,
    video: Arc<Mutex<nv12_gl::Frame>>,
    medidas: Mutex<Medidas>,
    ctx: OnceLock<egui::Context>,
    recentes: Mutex<Vec<recentes::Recente>>,
    chat: Mutex<VecDeque<social::LinhaChat>>,
    transferencias: Mutex<transferencia::Gerenciador>,
    clipboard_packets: Mutex<VecDeque<Vec<u8>>>,
    /// PCs com prévia nova no disco, para a janela recarregar.
    previas_novas: Mutex<Vec<u32>>,
}

impl Compartilhado {
    /// Guarda a prévia recebida, só se a conexão estiver salva e a imagem abrir.
    fn salva_previa(self: &Arc<Self>, codigo: u32, jpeg: Vec<u8>) {
        let c = self.clone();
        std::thread::spawn(move || {
            let salva = c
                .recentes
                .lock()
                .is_ok_and(|l| l.iter().any(|r| r.codigo == codigo));
            if salva
                && papel::abre(&jpeg).is_some()
                && recentes::grava(&recentes::previa(codigo), &jpeg).is_ok()
            {
                c.previas_novas.lock().unwrap().push(codigo);
                c.redesenha();
            }
        });
    }

    /// Qualidade lembrada para este PC.
    fn qualidade_salva(&self, codigo: u32) -> u8 {
        let l = self.recentes.lock().unwrap();
        l.iter()
            .find(|r| r.codigo == codigo)
            .map_or(0, |r| r.qualidade)
    }

    fn limpa_video(&self) {
        if let Ok(mut f) = self.video.lock() {
            f.width = 0;
            f.height = 0;
            f.bytes.clear();
            f.generation = f.generation.wrapping_add(1);
        }
        self.painel.lock().unwrap().video.clear();
    }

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
    Quadro {
        cab: CabQuadro,
        dados: Vec<u8>,
        chegou: u64,
    },
    Reinicia,
}

enum Cmd {
    /// Senha vazia = pede pra pessoa do outro PC aceitar. `lembrar` = guardar a senha (DPAPI) nos recentes.
    Conectar {
        codigo: u32,
        senha: String,
        lembrar: bool,
    },
    /// Sai da sessão (ou desiste da tentativa) aqui mesmo.
    Encerrar,
    Audio(audio::Settings),
    Chat(String),
    Extensao(Vec<u8>),
}

fn thread_decodificadora(
    lib: &'static CodecRuntime,
    rx: mpsc::Receiver<ParaDecodificar>,
    c: Arc<Compartilhado>,
) {
    let mut dec: Option<(Decodificador<'static>, Codec, bool)> = None;
    let mut nv12 = Vec::new();
    let mut ultima_medicao = None;
    let mut modo_cpu = false;
    let mut video_escuro_anterior = None;
    while let Ok(primeira) = rx.recv() {
        let mut lote = vec![primeira];
        while let Ok(m) = rx.try_recv() {
            lote.push(m);
        }
        // Se atrasou, decodifica tudo (quadros P dependem dos anteriores) mas só converte o último.
        let ultimo = lote
            .iter()
            .rposition(|m| matches!(m, ParaDecodificar::Quadro { .. }));
        for (i, m) in lote.into_iter().enumerate() {
            let ParaDecodificar::Quadro { cab, dados, chegou } = m else {
                dec = None;
                ultima_medicao = None;
                video_escuro_anterior = None;
                continue;
            };
            let forcar_cpu = c.decoder_cpu.load(Ordering::Relaxed);
            if forcar_cpu != modo_cpu {
                modo_cpu = forcar_cpu;
                dec = None;
                ultima_medicao = None;
                c.painel.lock().unwrap().video =
                    "Trocando o decodificador · aguardando quadro-chave".into();
                c.redesenha();
            }
            if dec.as_ref().is_none_or(|(_, cd, _)| *cd != cab.codec) {
                match Decodificador::novo_com_cpu(lib, cab.codec, modo_cpu) {
                    Ok(d) => {
                        let d3d11 = d.usa_d3d11_va();
                        c.medidas.lock().unwrap().decoder_d3d11 = d3d11;
                        eprintln!(
                            "decoder {}: FFmpeg {}",
                            cab.codec.rotulo(),
                            if d3d11 { "D3D11VA" } else { "CPU" }
                        );
                        dec = Some((d, cab.codec, false));
                    }
                    Err(e) => {
                        eprintln!("erro no decodificador: {e}");
                        c.painel.lock().unwrap().video = format!("Erro no decodificador: {e}");
                        c.redesenha();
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
            nv12.resize(lw * lh * 3 / 2, 0);
            let iniciou_decode_us = agora_us();
            let inicio_decode = Instant::now();
            let saida = d.alimenta(&dados, Some(i) == ultimo, &mut nv12, lw, lh);
            let duracao_decode = inicio_decode.elapsed().as_micros() as u64;
            {
                let mut m = c.medidas.lock().unwrap();
                m.decodificar.push(duracao_decode);
                m.fila.push(iniciou_decode_us.saturating_sub(chegou));
            }
            if let Saida::Imagem = saida {
                if ultima_medicao.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(1)) {
                    ultima_medicao = Some(Instant::now());
                    let (mut y_min, mut y_max) = (u8::MAX, u8::MIN);
                    for &y in &nv12[..lw * lh] {
                        y_min = y_min.min(y);
                        y_max = y_max.max(y);
                    }
                    let escuro = y_max <= 20;
                    let decoder = if d.usa_d3d11_va() { "D3D11VA" } else { "CPU" };
                    let status = if escuro {
                        " · quadro decodificado escuro"
                    } else {
                        ""
                    };
                    let medicao = format!("{lw}×{lh} · {decoder} · luma {y_min}–{y_max}{status}");
                    if video_escuro_anterior != Some(escuro) {
                        registro::conexao(&format!("vídeo recebido: {medicao}"));
                        video_escuro_anterior = Some(escuro);
                    }
                    c.painel.lock().unwrap().video = medicao;
                }
                {
                    let mut m = c.medidas.lock().unwrap();
                    m.quadros += 1;
                }
                {
                    let mut video = c.video.lock().unwrap();
                    std::mem::swap(&mut video.bytes, &mut nv12);
                    (video.width, video.height) = (lw, lh);
                    video.generation = video.generation.wrapping_add(1);
                }
                let mut p = c.painel.lock().unwrap();
                (p.monitor, p.monitores) = (cab.monitor, cab.monitores);
                drop(p);
                c.redesenha();
            }
        }
    }
}

/// Por que a conexão não abriu, do jeito que quem está tentando entende e sabe o que fazer.
fn falha_ao_abrir(sem_candidatos: bool, pc_calado: bool) -> &'static str {
    if sem_candidatos {
        "o ponto de encontro não respondeu à consulta (confira a internet deste PC)"
    } else if pc_calado {
        "o PC foi achado, mas não respondeu à chamada. Confira se ele está ligado, com internet e \
         com o silli aberto (se estiver, feche e abra o silli lá) e tente de novo"
    } else {
        "o PC respondeu, mas a conexão não abriu por esta rede (NAT ou firewall). Tente de outra \
         rede, como o roteador do celular"
    }
}

struct Pendente {
    codigo: u32,
    senha: String,
    pedido: u32,
    desde: Instant,
    local: Option<BuscaLan>,
    candidatos: Vec<SocketAddr>,
    ultima_sonda: Option<Instant>,
    /// Identidade do PC (veio do ponto de encontro): confere a assinatura do desafio.
    chave_pc: Option<[u8; 32]>,
    /// Resposta já calculada pro desafio repetido (mesmo nonce → mesma resposta, mesmas chaves).
    cache: Option<([u8; 16], Vec<u8>)>,
    lembrar: bool,
    /// Nome do PC acessado (veio assinado no desafio) — vai pros recentes.
    nome_pc: Option<String>,
    /// O ponto de encontro avisou que o PC não respondeu à chamada (`PC_CALADO`).
    calado: bool,
}

struct BuscaLan {
    redes: lan::SubRedes,
    destinos: Vec<SocketAddr>,
    oferta: Option<(SocketAddr, Instant)>,
    repetiu: bool,
}

impl BuscaLan {
    fn envia(&self, rx: &Receptor, codigo: u32, pedido: u32) {
        if let Some((destino, _)) = self.oferta {
            rx.envia_para(&Msg::ChamadaLan { codigo, pedido }.bytes(), destino);
        } else {
            let pacote = Msg::ProcuraLan { codigo, pedido }.bytes();
            for &destino in &self.destinos {
                rx.envia_para(&pacote, destino);
            }
        }
    }
}

fn encerra_local(
    rx: &mut Receptor,
    c: &Compartilhado,
    tx_dec: &mpsc::Sender<ParaDecodificar>,
    som: &audio::Playback,
) {
    rx.encerra();
    som.reset();
    c.transferencias.lock().unwrap().reset();
    c.clipboard_packets.lock().unwrap().clear();
    let _ = tx_dec.send(ParaDecodificar::Reinicia);
    let mut p = c.painel.lock().unwrap();
    p.par = None;
    p.autenticada = false;
    p.audio.clear();
    p.telemetria_host.clear();
    p.telemetria_entrada.clear();
    drop(p);
    c.limpa_video();
    c.redesenha();
}

fn thread_rede(
    sock: UdpSocket,
    pontos_cfg: Vec<String>,
    c: Arc<Compartilhado>,
    tx_dec: mpsc::Sender<ParaDecodificar>,
    rx_ev: mpsc::Receiver<Ev>,
    rx_cmd: mpsc::Receiver<Cmd>,
    exige_cifra: bool,
) -> io::Result<()> {
    let porta = sock.local_addr()?.port();
    let broadcast = sock.set_broadcast(true).is_ok();
    let mut pontos = Vec::new();
    registro::conexao(&format!("{TITULO_APP}: receptor UDP local {porta}"));
    let mut rx = Receptor::new(sock);
    rx.permite_video_sem_cifra(!exige_cifra);
    let mut canal = CanalEnvio::default();
    let mut prox_print = u64::MAX;
    let (mut perdidos, mut eventos) = (0u32, 0u32);
    let mut pendente: Option<Pendente> = None;
    let mut pediu_diagnostico_entrada = false;
    let mut previa = papel::Recebe::default();
    // Quantas vezes ainda pede a prévia nesta sessão, e quando.
    let mut pede_previa = (0u8, Instant::now());
    let mut ultima_busca: Option<Instant> = None;
    let c_audio = c.clone();
    let som = audio::Playback::new(move |error| {
        if let Ok(mut p) = c_audio.painel.lock() {
            p.audio = error;
        }
        c_audio.redesenha();
    });
    let mut audio_cfg = audio::Settings::default();
    let mut chat_id = u32::from_le_bytes(config::aleatorio::<4>());
    let mut chat_pendente: VecDeque<(u32, String, Instant, u8)> = VecDeque::new();
    let mut chat_vistos: VecDeque<u32> = VecDeque::new();
    loop {
        // Descoberta e transporte compartilham a porta UDP.
        while let Ok(cmd) = rx_cmd.try_recv() {
            match cmd {
                Cmd::Conectar {
                    codigo,
                    senha,
                    lembrar,
                } => {
                    if ultima_busca.is_some_and(|t| t.elapsed() < lan::REPETE) {
                        continue;
                    }
                    encerra_local(&mut rx, &c, &tx_dec, &som);
                    let pedido = u32::from_le_bytes(config::aleatorio::<4>());
                    let redes = lan::SubRedes::locais();
                    let destinos = if broadcast {
                        redes.broadcasts()
                    } else {
                        Vec::new()
                    };
                    let busca = BuscaLan {
                        redes,
                        destinos,
                        oferta: None,
                        repetiu: false,
                    };
                    busca.envia(&rx, codigo, pedido);
                    let agora = Instant::now();
                    ultima_busca = Some(agora);
                    c.aviso(format!(
                        "procurando {} na rede local…",
                        formata_codigo(codigo)
                    ));
                    pendente = Some(Pendente {
                        codigo,
                        senha,
                        pedido,
                        desde: agora,
                        local: Some(busca),
                        candidatos: Vec::new(),
                        ultima_sonda: None,
                        chave_pc: None,
                        cache: None,
                        lembrar,
                        nome_pc: None,
                        calado: false,
                    });
                }
                Cmd::Encerrar => {
                    if rx.sessao.is_some() {
                        // avisa o outro lado (pelo canal confiável) e sai daqui na hora
                        canal.empurra(Ev::Controle {
                            cmd: CMD_DESCONECTAR,
                            arg: 0,
                        });
                        if let Some(p) = canal.pacote(agora_us()) {
                            rx.envia_ao_par(&p);
                        }
                    }
                    pendente = None;
                    encerra_local(&mut rx, &c, &tx_dec, &som);
                    // Cancelar ou encerrar não é falha.
                    c.painel.lock().unwrap().tentativa = Tentativa::Parada;
                    c.aviso("");
                }
                Cmd::Audio(settings) => {
                    audio_cfg = settings;
                    som.configure(settings);
                    c.painel.lock().unwrap().audio = if settings.ouvir {
                        "Aguardando áudio do PC acessado…".into()
                    } else {
                        "Áudio desativado".into()
                    };
                    if rx.sessao.is_some() && (!exige_cifra || rx.cifrado()) {
                        canal.empurra(Ev::Controle {
                            cmd: CMD_AUDIO,
                            arg: settings.flags(),
                        });
                    }
                    c.redesenha();
                }
                Cmd::Chat(texto) => {
                    if !rx.cifrado() || rx.sessao.is_none() {
                        c.aviso("o chat só funciona durante uma sessão autenticada");
                        continue;
                    }
                    if chat_pendente.len() >= 64 {
                        c.aviso("aguarde as mensagens pendentes do chat serem confirmadas");
                        continue;
                    }
                    let id = chat_id;
                    chat_id = chat_id.wrapping_add(1);
                    if let Some(packet) = social::chat(id, &texto) {
                        let texto = social::le(&packet)
                            .and_then(|p| match p {
                                social::Pacote::Chat { texto, .. } => Some(texto),
                                _ => None,
                            })
                            .unwrap_or_default();
                        rx.envia_ao_par(&packet);
                        social::registra(&mut c.chat.lock().unwrap(), true, texto.clone());
                        chat_pendente.push_back((id, texto, Instant::now(), 1));
                        c.redesenha();
                    }
                }
                Cmd::Extensao(packet) => {
                    if rx.cifrado() && rx.sessao.is_some() && social::eh_extensao(&packet) {
                        rx.envia_ao_par(&packet);
                    }
                }
            }
        }
        if let Some(p) = pendente.as_mut() {
            if let Some(busca) = p.local.as_mut() {
                let (inicio, prazo) = busca
                    .oferta
                    .map_or((p.desde, lan::ESPERA), |(_, t)| (t, lan::ABERTURA));
                if p.cache.is_none() && (busca.destinos.is_empty() || inicio.elapsed() >= prazo) {
                    encerra_local(&mut rx, &c, &tx_dec, &som);
                    pontos = pontos_cfg
                        .iter()
                        .filter_map(|p| resolve(p, silli_ponto::PORTA_PADRAO))
                        .collect();
                    if pontos.is_empty() {
                        c.aviso("PC indisponível na rede local e ponto de encontro indisponível");
                        pendente = None;
                        continue;
                    }
                    p.local = None;
                    p.chave_pc = None;
                    p.candidatos.clear();
                    p.ultima_sonda = None;
                    p.pedido = u32::from_le_bytes(config::aleatorio::<4>());
                    p.desde = Instant::now();
                    registro::conexao(&format!(
                        "LAN indisponível; consulta enviada à VPS; pedido {}",
                        p.pedido
                    ));
                    for &ponto in &pontos {
                        let locais = candidato_local(ponto, porta);
                        rx.envia_para(
                            &Msg::Procura {
                                codigo: p.codigo,
                                pedido: p.pedido,
                                locais,
                            }
                            .bytes(),
                            ponto,
                        );
                    }
                    c.aviso(format!(
                        "procurando {} pelo ponto de encontro…",
                        formata_codigo(p.codigo)
                    ));
                } else if p.cache.is_none()
                    && !busca.repetiu
                    && rx.sessao.is_none()
                    && inicio.elapsed() >= lan::REPETE
                {
                    busca.envia(&rx, p.codigo, p.pedido);
                    busca.repetiu = true;
                }
            }
            if rx.sessao.is_none()
                && !p.candidatos.is_empty()
                && p.ultima_sonda
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
            {
                rx.abre_caminhos(&p.candidatos);
                p.ultima_sonda = Some(Instant::now());
            }
            if p.local.is_none()
                && rx.sessao.is_none()
                && p.desde.elapsed() > Duration::from_secs(12)
            {
                let motivo = falha_ao_abrir(p.candidatos.is_empty(), p.calado);
                c.aviso(format!("{}: {motivo}", formata_codigo(p.codigo)));
                registro::conexao(&format!(
                    "pedido {} expirou: {motivo}; candidatos {:?}",
                    p.pedido, p.candidatos
                ));
                pendente = None;
            }
        }

        for ev in rx.passo_filtrado(Duration::from_millis(1), |de| {
            pendente
                .as_ref()
                .and_then(|p| p.local.as_ref())
                .is_none_or(|lan| lan.oferta.is_some_and(|(par, _)| par == de))
        })? {
            match ev {
                EventoRx::Externo(de, b) if pontos.contains(&de) => match Msg::le(&b) {
                    Some(Msg::Situacao { pedido, situacao })
                        if situacao == silli_ponto::PC_CALADO
                            && pendente.as_ref().is_some_and(|p| {
                                p.local.is_none() && p.pedido == pedido && rx.sessao.is_none()
                            }) =>
                    {
                        let p = pendente.as_mut().unwrap();
                        p.calado = true;
                        registro::conexao(&format!(
                            "pedido {pedido}: o ponto avisou que o PC não respondeu à chamada"
                        ));
                        c.aviso("o PC foi achado, mas ainda não respondeu… (esperando mais um pouco)");
                    }
                    Some(Msg::Encontrado {
                        pedido,
                        situacao,
                        chave,
                        candidatos,
                    }) if pendente
                        .as_ref()
                        .is_some_and(|p| p.local.is_none() && p.pedido == pedido) =>
                    {
                        match situacao {
                            silli_ponto::OK => {
                                if chave == [0; 32] {
                                    c.aviso("o ponto de encontro não confirmou a identidade deste PC; conexão cancelada");
                                    pendente = None;
                                    continue;
                                }
                                let p = pendente.as_mut().unwrap();
                                p.chave_pc = Some(chave);
                                p.candidatos = candidatos.into_iter().map(SocketAddr::V4).collect();
                                p.ultima_sonda = None;
                                registro::conexao(&format!(
                                    "pedido {pedido}: PC encontrado; abrindo caminhos {:?}",
                                    p.candidatos
                                ));
                                c.aviso(format!(
                                    "achei — abrindo conexão direta ({} caminho(s))…",
                                    p.candidatos.len()
                                ))
                            }
                            silli_ponto::NAO_ENCONTRADO => {
                                c.aviso(format!(
                                    "{} não está ligado (ou o código está errado)",
                                    formata_codigo(pendente.as_ref().unwrap().codigo)
                                ));
                                pendente = None;
                            }
                            _ => {
                                c.aviso("tentativas demais — espere um minuto");
                                pendente = None;
                            }
                        }
                    }
                    _ => {}
                },
                EventoRx::Externo(de, b) => {
                    let Some(Msg::EncontradoLan {
                        codigo,
                        pedido,
                        chave,
                    }) = Msg::le(&b)
                    else {
                        continue;
                    };
                    if de.port() != silli_ponto::PORTA_LAN || chave == [0; 32] {
                        continue;
                    }
                    let Some(p) = pendente
                        .as_mut()
                        .filter(|p| p.codigo == codigo && p.pedido == pedido)
                    else {
                        continue;
                    };
                    let Some(busca) = p
                        .local
                        .as_mut()
                        .filter(|b| b.oferta.is_none() && b.redes.contem_par(de))
                    else {
                        continue;
                    };
                    p.chave_pc = Some(chave);
                    busca.oferta = Some((de, Instant::now()));
                    busca.repetiu = false;
                    busca.envia(&rx, codigo, pedido);
                    c.aviso("PC encontrado na rede local, conectando…");
                }
                EventoRx::NovaSessao(de, id) => {
                    som.reset();
                    c.transferencias.lock().unwrap().reset();
                    c.clipboard_packets.lock().unwrap().clear();
                    registro::conexao(&format!("transporte conectado a {de}; sessão {id:08x}"));
                    println!("\n[{de}] conectou (sessão {id:08x})");
                    println!(
                        "  {:>4} {:>5} {:>8} {:>6} {:>13} {:>13} {:>5} {:>7}",
                        "t",
                        "qps",
                        "chegando",
                        "fila",
                        "quadro p50/95",
                        "decod p50/95",
                        "perd",
                        "entrada"
                    );
                    let _ = tx_dec.send(ParaDecodificar::Reinicia);
                    canal = CanalEnvio::default();
                    pediu_diagnostico_entrada = false;
                    previa = papel::Recebe::default();
                    pede_previa.0 = 0;
                    chat_pendente.clear();
                    chat_vistos.clear();
                    chat_id = u32::from_le_bytes(config::aleatorio::<4>());
                    c.chat.lock().unwrap().clear();
                    while rx_ev.try_recv().is_ok() {} // nada de teclas da sessão anterior
                    prox_print = agora_us() + 1_000_000;
                    (perdidos, eventos) = (0, 0);
                    // Sessão que ninguém pediu (no modo seguro) não aparece: sem aperto de mão, sem imagem.
                    if pendente.is_some() || !exige_cifra {
                        let mut p = c.painel.lock().unwrap();
                        p.par = Some(de);
                        p.autenticada = false;
                        p.status = "conectando…".into();
                        p.telemetria_host.clear();
                        p.telemetria_entrada.clear();
                        drop(p);
                        c.redesenha();
                    }
                }
                EventoRx::Quadro(q) => {
                    if exige_cifra && !rx.cifrado() {
                        continue; // imagem sem criptografia não é mostrada
                    }
                    let Some((cab, dados)) = desembala(&q.dados) else {
                        continue;
                    };
                    if cab.largura == 0 || cab.altura == 0 {
                        continue;
                    }
                    c.total_quadros
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let _ = tx_dec.send(ParaDecodificar::Quadro {
                        cab,
                        dados: dados.to_vec(),
                        chegou: q.completo_us,
                    });
                }
                EventoRx::Perdidos(n) => perdidos += n,
                EventoRx::Outro(b) => {
                    if rx.cifrado() {
                        if transferencia::le(&b).is_some() {
                            let respostas = c.transferencias.lock().unwrap().receber(&b);
                            for resposta in respostas {
                                rx.envia_ao_par(&resposta);
                            }
                            c.redesenha();
                            continue;
                        }
                        if let Some(p) = papel::le(&b) {
                            let papel::Pacote::Parte {
                                id,
                                indice,
                                total,
                                dados,
                            } = p
                            else {
                                continue;
                            };
                            // Só a prévia que pedimos, e só uma por sessão.
                            if pede_previa.0 > 0 {
                                let jpeg = previa.parte(id, indice, total, dados);
                                if let (Some(jpeg), Some(p)) = (jpeg, &pendente) {
                                    c.salva_previa(p.codigo, jpeg);
                                    pede_previa.0 = 0;
                                }
                            }
                            continue;
                        }
                        if social::eh_clipboard(&b) {
                            let mut fila = c.clipboard_packets.lock().unwrap();
                            if fila.len() < 64 {
                                fila.push_back(b);
                            }
                            drop(fila);
                            c.redesenha();
                            continue;
                        }
                        match social::le(&b) {
                            Some(social::Pacote::Chat { id, texto }) => {
                                rx.envia_ao_par(&social::chat_ack(id));
                                if !chat_vistos.contains(&id) {
                                    chat_vistos.push_back(id);
                                    while chat_vistos.len() > 128 {
                                        chat_vistos.pop_front();
                                    }
                                    social::registra(&mut c.chat.lock().unwrap(), false, texto);
                                    c.redesenha();
                                }
                                continue;
                            }
                            Some(social::Pacote::ChatAck { id }) => {
                                chat_pendente.retain(|p| p.0 != id);
                                continue;
                            }
                            Some(_) => {}
                            None => {}
                        }
                    }
                    if let Some(message) = servico::le_mensagem(&b) {
                        if rx.cifrado() {
                            if let Some(metrica) = message.strip_prefix("VIDEO:") {
                                c.painel.lock().unwrap().telemetria_host = metrica.to_owned();
                                c.redesenha();
                            } else if let Some(status) = message.strip_prefix("ENTRADA:") {
                                c.painel.lock().unwrap().telemetria_entrada = status.to_owned();
                                c.redesenha();
                            } else if let Some(n) = qualidade::le_confirmacao(message) {
                                c.painel.lock().unwrap().qualidade_confirmada = n;
                                c.redesenha();
                            } else {
                                c.aviso(message);
                            }
                        }
                    } else if let Some(packet) = audio::parse(&b) {
                        if !exige_cifra || rx.cifrado() {
                            c.total_audio
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            som.push(packet);
                        }
                    } else if let Some(text) = audio::parse_status(&b) {
                        if audio_cfg.ouvir && (!exige_cifra || rx.cifrado()) {
                            c.painel.lock().unwrap().audio = text;
                            c.redesenha();
                        }
                    } else if let Some(s) = le_ack(&b) {
                        canal.confirma(s);
                    } else if let Some(d) = aperto::le_desafio(&b) {
                        // Desafio do PC acessado: confere a identidade dele e responde (senha ou pedido de aceite).
                        let Some(p) = pendente.as_mut().filter(|p| p.chave_pc.is_some()) else {
                            continue;
                        };
                        if let Some((nonce, pkt)) = &p.cache {
                            if *nonce == d.nonce {
                                let pkt = pkt.clone();
                                rx.envia_ao_par(&pkt);
                                continue;
                            }
                        }
                        match aperto::responde(
                            &d,
                            p.chave_pc,
                            p.codigo,
                            &p.senha,
                            &aperto::meu_nome(),
                        ) {
                            Ok((pkt, cifra)) => {
                                rx.prepara_cifra(cifra);
                                rx.envia_ao_par(&pkt);
                                let msg = if p.senha.trim().is_empty() {
                                    "pedindo pra pessoa do outro PC aceitar…"
                                } else {
                                    "conferindo a senha…"
                                };
                                p.cache = Some((d.nonce, pkt));
                                p.nome_pc = Some(d.nome()); // assinatura já conferida em `responde`
                                c.aviso(msg);
                            }
                            Err(m) => {
                                if p.local.is_some() {
                                    continue;
                                }
                                c.aviso(m);
                                pendente = None;
                                encerra_local(&mut rx, &c, &tx_dec, &som);
                            }
                        }
                    } else if let Some(r) = aperto::le_resposta(&b) {
                        match r {
                            aperto::ACEITO => {
                                rx.confirma_cifra();
                                c.painel.lock().unwrap().autenticada = true;
                                canal.empurra(Ev::Controle {
                                    cmd: CMD_AUDIO,
                                    arg: audio_cfg.flags(),
                                });
                                c.aviso("");
                                if let Some(p) = &pendente {
                                    let nome = p
                                        .nome_pc
                                        .clone()
                                        .filter(|n| !n.trim().is_empty())
                                        .unwrap_or_else(|| formata_codigo(p.codigo));
                                    let senha = (p.lembrar && !p.senha.trim().is_empty())
                                        .then(|| p.senha.trim());
                                    recentes::lembra(
                                        &mut c.recentes.lock().unwrap(),
                                        p.codigo,
                                        &nome,
                                        senha,
                                    );
                                }
                            }
                            aperto::AGUARDANDO => c.aviso(aperto::texto_resposta(r)),
                            _ => {
                                c.aviso(aperto::texto_resposta(r));
                                pendente = None;
                                encerra_local(&mut rx, &c, &tx_dec, &som);
                            }
                        }
                    }
                }
                EventoRx::FimSessao(s) => {
                    som.reset();
                    c.transferencias.lock().unwrap().reset();
                    c.clipboard_packets.lock().unwrap().clear();
                    println!(
                        "\n[{}] desconectou · {} quadros · {} salvos pelo FEC · {} salvos por reenvio · {} perdidos",
                        s.par, s.ok, s.recuperados, s.mont.salvos_por_reenvio, s.perdidos
                    );
                    let _ = tx_dec.send(ParaDecodificar::Reinicia);
                    prox_print = u64::MAX;
                    if pendente
                        .as_ref()
                        .is_some_and(|p| p.local.is_none() || p.cache.is_some())
                    {
                        pendente = None;
                        c.aviso("sessão encerrada");
                    }
                    let mut p = c.painel.lock().unwrap();
                    p.par = None;
                    p.caiu();
                    p.audio.clear();
                    p.telemetria_host.clear();
                    p.telemetria_entrada.clear();
                    drop(p);
                    c.limpa_video();
                    c.redesenha();
                }
            }
        }
        if c.painel.lock().unwrap().acompanha(pendente.is_some()) {
            c.redesenha();
        }
        // Mouse/teclado/comandos → outro PC (confiável, com repetição até confirmar).
        if rx.cifrado() && !pediu_diagnostico_entrada {
            canal.empurra(Ev::Controle {
                cmd: CMD_DIAGNOSTICO_ENTRADA,
                arg: 0,
            });
            pediu_diagnostico_entrada = true;
            let codigo = pendente.as_ref().map(|p| p.codigo);
            let n = codigo.map_or(0, |codigo| c.qualidade_salva(codigo));
            // Pede sempre, até a padrão: a confirmação mostra se o PC sabe trocar.
            canal.empurra(Ev::Controle {
                cmd: CMD_QUALIDADE,
                arg: n.into(),
            });
            c.painel.lock().unwrap().pede_qualidade(codigo, n);
            pede_previa = (5, Instant::now() + Duration::from_secs(1));
        }
        if rx.cifrado() && pede_previa.0 > 1 && Instant::now() >= pede_previa.1 {
            // O último "1" só mantém a porta aberta para a resposta do último pedido.
            pede_previa = (pede_previa.0 - 1, Instant::now() + Duration::from_secs(4));
            rx.envia_ao_par(&papel::pede());
        }
        while let Ok(e) = rx_ev.try_recv() {
            if rx.sessao.is_some() {
                canal.empurra(e);
                eventos += 1;
            }
        }
        if canal.saturou() {
            canal = CanalEnvio::default();
            pendente = None;
            c.painel.lock().unwrap().caiu();
            encerra_local(&mut rx, &c, &tx_dec, &som);
            c.aviso("Sessão encerrada: a fila de mouse e teclado deixou de avançar.");
            continue;
        }
        if let Some(p) = canal.pacote(agora_us()) {
            rx.envia_ao_par(&p);
        }
        if rx.cifrado() {
            let agora = Instant::now();
            for (id, texto, enviado, tentativas) in &mut chat_pendente {
                if enviado.elapsed() >= Duration::from_millis(350) && *tentativas < 20 {
                    if let Some(packet) = social::chat(*id, texto) {
                        rx.envia_ao_par(&packet);
                    }
                    *enviado = agora;
                    *tentativas += 1;
                }
            }
            chat_pendente.retain(|p| p.3 < 20 || p.2.elapsed() < Duration::from_secs(7));
        } else {
            chat_pendente.clear();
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
                    println!(
                        "        ({} quadros ignorados esperando o primeiro quadro-chave)",
                        m.ignorados
                    );
                    m.ignorados = 0;
                }
                let ms_por_quadro = if m.quadros == 0 {
                    0.0
                } else {
                    1000.0 / m.quadros as f64
                };
                c.painel.lock().unwrap().status = format!(
                    "{} · {} qps (~{ms_por_quadro:.1} ms/quadro) · {:.1} Mbps · rede {}/{} ms p50/p95 · montagem {}/{} ms p50/p95 · fila {}/{} ms p50/p95 · perdidos {} · salvos por reenvio {}",
                    if m.decoder_d3d11 { "D3D11VA" } else { "CPU" },
                    m.quadros,
                    s.bytes_janela as f64 * 8.0 / 1e6,
                    ms(percentil(&s.atrasos, 0.5)),
                    ms(percentil(&s.atrasos, 0.95)),
                    ms(percentil(&m.decodificar, 0.5)),
                    ms(percentil(&m.decodificar, 0.95)),
                    ms(percentil(&m.fila, 0.5)),
                    ms(percentil(&m.fila, 0.95)),
                    perdidos,
                    s.mont.salvos_por_reenvio
                );
                m.decodificar.clear();
                m.fila.clear();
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

fn sobe_quem_ve(
    porta: u16,
    cfg: &Config,
    exige_cifra: bool,
) -> io::Result<(Arc<Compartilhado>, mpsc::Sender<Cmd>, Rede)> {
    let (c, tx_ev, tx_cmd, rede) = sobe_quem_ve_com_ev(porta, cfg, exige_cifra)?;
    drop(tx_ev);
    Ok((c, tx_cmd, rede))
}

fn sobe_quem_ve_com_ev(
    porta: u16,
    cfg: &Config,
    exige_cifra: bool,
) -> io::Result<(
    Arc<Compartilhado>,
    mpsc::Sender<Ev>,
    mpsc::Sender<Cmd>,
    Rede,
)> {
    let lib: &'static CodecRuntime =
        Box::leak(Box::new(CodecRuntime::carrega().map_err(io::Error::other)?));
    let sock = abre(SocketAddr::from(([0, 0, 0, 0], porta)), 16 << 20, 1 << 20).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("porta UDP {porta}: {e} (outro Silli aberto?)"),
        )
    })?;
    println!("silli: recebendo em UDP {porta} (decoder FFmpeg D3D11VA com fallback CPU)");
    let pontos = cfg.pontos.clone();
    let c: Arc<Compartilhado> = Arc::default();
    *c.recentes.lock().unwrap() = recentes::carrega();
    let (tx_dec, rx_dec) = mpsc::channel::<ParaDecodificar>();
    let c_dec = c.clone();
    std::thread::spawn(move || thread_decodificadora(lib, rx_dec, c_dec));
    let (tx_ev, rx_ev) = mpsc::channel::<Ev>();
    let (tx_cmd, rx_cmd) = mpsc::channel::<Cmd>();
    let c_rede = c.clone();
    let rede = std::thread::spawn(move || {
        thread_rede(sock, pontos, c_rede, tx_dec, rx_ev, rx_cmd, exige_cifra)
    });
    Ok((c, tx_ev, tx_cmd, rede))
}

/// `fecha_minimiza`: no app de verdade, o X só minimiza — fechar derrubaria o acesso a este PC.
fn janela_quem_ve(
    porta: u16,
    cfg: Config,
    estado: Arc<Mutex<EstadoAnfitriao>>,
    conectar: Option<(u32, String)>,
    exige_cifra: bool,
    fecha_minimiza: bool,
) -> io::Result<()> {
    let (c, tx_ev, tx_cmd, _rede) = sobe_quem_ve_com_ev(porta, &cfg, exige_cifra)?;
    if let Some((codigo, senha)) = conectar {
        let _ = tx_cmd.send(Cmd::Conectar {
            codigo,
            senha,
            lembrar: false,
        });
    }
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITULO_APP)
            .with_icon(tema::icone_da_janela())
            .with_min_inner_size([360.0, 480.0])
            .with_inner_size([1280.0, 760.0]),
        // Sem vsync: a imagem vai pra tela assim que fica pronta (vsync seguraria até 1 quadro).
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let c_app = c.clone();
    let cfg_app = cfg.clone();
    eframe::run_native(
        TITULO_APP,
        opcoes,
        Box::new(move |cc| {
            let _ = c_app.ctx.set(cc.egui_ctx.clone());
            tema::aplica(&cc.egui_ctx);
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
                tema::confere_movimento();
                ctx2.request_repaint();
            });
            Ok(Box::new(AppSilli::new(
                c_app,
                tx_ev,
                tx_cmd,
                estado,
                fecha_minimiza,
                cfg_app,
            )))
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
    cfg: Config,
    campo_codigo: String,
    campo_senha: String,
    nova_senha_acesso: String,
    mostrar_senha_atual: bool,
    /// O último aviso de senha foi conferido relendo o que ficou gravado (verde) ou é um erro.
    senha_conferida: bool,
    aviso_opcoes: String,
    conexoes: conexoes::Conexoes,
    marca: Option<tema::Marca>,
    /// Código, senha e "lembrar" da última tentativa (só na memória).
    ultima_conexao: Option<(u32, String, bool)>,
    /// O código já foi digitado até o fim: agora dá para apontar erro.
    codigo_conferido: bool,
    /// A tela de Configurações está aberta no lugar da inicial.
    configuracoes: bool,
    /// Até quando (s) o botão mostra "Copiado".
    copiado_ate: f64,
    /// Mantém aberto o menu “Mais” da sessão (só nas fotos de teste).
    abre_mais: bool,
    /// Quem abriu cada janela recebe o foco de volta quando ela fecha.
    dono_chat: Option<egui::Id>,
    dono_arquivos: Option<egui::Id>,
    arquivos_estava_aberta: bool,
    pedido_aberto: bool,
    foco_antes_do_pedido: Option<egui::Id>,
    /// Até onde a barra da sessão desce: as janelas abrem abaixo dela.
    base_da_barra: f32,
    nv12: nv12_gl::Renderer,
    origem: (usize, usize),
    rect_imagem: Option<egui::Rect>,
    tela_cheia: bool,
    mouse_capturado: bool,
    cursor_grab_aplicado: bool,
    captura_aviso_ate: f64,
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
    /// O olho do campo de senha da tela inicial.
    ver_senha: bool,
    /// "Inserir código" (lista vazia) pede o foco no campo do código.
    focar_codigo: bool,
    /// Último pedido de acesso que já recebeu o foco em "Recusar".
    pedido_focado: u64,
    /// O olho do campo "Nova senha" das Configurações.
    ver_nova_senha: bool,
    audio_cfg: audio::Settings,
    chat_aberto: bool,
    chat_input: String,
    chat_input_focado: bool,
    chat_rect: Option<egui::Rect>,
    transfer_aberto: bool,
    transferencia_pedido_visto: Option<u32>,
    transferencia_sessao_ativa: bool,
    clipboard_sync: bool,
    clipboard_peer_sync: bool,
    clipboard_config_next: Instant,
    clipboard_last: Option<String>,
    clipboard_pending: Option<(u32, Vec<Vec<u8>>, Instant, u8)>,
    clipboard_receiver: social::ReceptorClipboard,
    clipboard_next_id: u32,
    clipboard_poll_at: Instant,
    clipboard_status: String,
    atualizacao_tx: mpsc::Sender<atualizador::EventoAtualizacao>,
    atualizacao_rx: mpsc::Receiver<atualizador::EventoAtualizacao>,
    atualizacao_status: String,
    atualizacao_release: Option<atualizador::Release>,
    atualizacao_ocupada: bool,
}

impl AppSilli {
    fn new(
        c: Arc<Compartilhado>,
        tx_ev: mpsc::Sender<Ev>,
        tx_cmd: mpsc::Sender<Cmd>,
        estado: Arc<Mutex<EstadoAnfitriao>>,
        fecha_minimiza: bool,
        cfg: Config,
    ) -> Self {
        let conexoes = conexoes::Conexoes::nova(&c.recentes.lock().unwrap());
        let (atualizacao_tx, atualizacao_rx) = mpsc::channel();
        let tx_verifica = atualizacao_tx.clone();
        std::thread::spawn(move || {
            let _ = tx_verifica.send(atualizador::EventoAtualizacao::Verificado(
                atualizador::verifica(),
            ));
        });
        Self {
            c,
            tx_ev,
            tx_cmd,
            estado,
            cfg,
            fecha_minimiza,
            sair: false,
            pedido_visto: 0,
            lembrar_senha: false,
            ver_senha: false,
            focar_codigo: false,
            pedido_focado: 0,
            ver_nova_senha: false,
            audio_cfg: audio::Settings::default(),
            chat_aberto: false,
            chat_input: String::new(),
            chat_input_focado: false,
            chat_rect: None,
            transfer_aberto: false,
            transferencia_pedido_visto: None,
            transferencia_sessao_ativa: false,
            clipboard_sync: clipboard::sincronizacao_habilitada(),
            clipboard_peer_sync: false,
            clipboard_config_next: Instant::now(),
            clipboard_last: None,
            clipboard_pending: None,
            clipboard_receiver: social::ReceptorClipboard::default(),
            clipboard_next_id: u32::from_le_bytes(config::aleatorio::<4>()),
            clipboard_poll_at: Instant::now(),
            clipboard_status: String::new(),
            atualizacao_tx,
            atualizacao_rx,
            atualizacao_status: "Verificando atualizações…".into(),
            atualizacao_release: None,
            atualizacao_ocupada: true,
            campo_codigo: String::new(),
            campo_senha: String::new(),
            nova_senha_acesso: String::new(),
            mostrar_senha_atual: false,
            senha_conferida: false,
            aviso_opcoes: String::new(),
            conexoes,
            marca: None,
            ultima_conexao: None,
            codigo_conferido: false,
            configuracoes: false,
            copiado_ate: 0.0,
            abre_mais: false,
            dono_chat: None,
            dono_arquivos: None,
            arquivos_estava_aberta: false,
            pedido_aberto: false,
            foco_antes_do_pedido: None,
            base_da_barra: 0.0,
            nv12: nv12_gl::Renderer::default(),
            origem: (0, 0),
            rect_imagem: None,
            tela_cheia: false,
            mouse_capturado: false,
            cursor_grab_aplicado: false,
            captura_aviso_ate: 0.0,
            barra_ate: 0.0,
            botoes: [false; 3],
            ultima_pos: None,
            tinha_foco: false,
        }
    }

    fn alterna_tela_cheia(&mut self, ctx: &egui::Context) {
        let saindo = self.tela_cheia;
        self.tela_cheia = !self.tela_cheia;
        if saindo {
            self.mouse_capturado = false;
        }
        self.captura_aviso_ate = 0.0;
        self.ultima_pos = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.tela_cheia));
        self.barra_ate = if self.tela_cheia {
            ctx.input(|i| i.time) + 2.0
        } else {
            0.0
        };
    }

    fn atualiza_captura_mouse(&mut self, ctx: &egui::Context, sessao: bool) {
        let capturar = sessao && self.mouse_capturado && win::janela_em_foco();
        if capturar == self.cursor_grab_aplicado {
            return;
        }
        let grab = if capturar {
            egui::viewport::CursorGrab::Locked
        } else {
            egui::viewport::CursorGrab::None
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(grab));
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!capturar));
        self.cursor_grab_aplicado = capturar;
        self.ultima_pos = None;
    }

    fn manda(&self, e: Ev) {
        let _ = self.tx_ev.send(e);
    }

    fn envia_chat(&mut self, texto: String) {
        let Some(packet) = social::chat(0, texto.trim()) else {
            return;
        };
        let Some(texto) = social::le(&packet).and_then(|p| match p {
            social::Pacote::Chat { texto, .. } => Some(texto),
            _ => None,
        }) else {
            return;
        };
        let viewer = self.c.painel.lock().map(|p| p.autenticada).unwrap_or(false);
        if viewer {
            let _ = self.tx_cmd.send(Cmd::Chat(texto));
            return;
        }
        if let Ok(mut estado) = self.estado.lock() {
            if estado.em_sessao.is_none() || estado.chat_saida.len() >= 64 {
                return;
            }
            if !servico::instalado() {
                social::registra(&mut estado.chat, true, texto.clone());
            }
            estado.chat_saida.push_back(texto);
        }
    }

    fn envia_extensao(&mut self, packet: Vec<u8>) {
        if !social::eh_extensao(&packet) {
            return;
        }
        let viewer = self.c.painel.lock().map(|p| p.autenticada).unwrap_or(false);
        if viewer {
            let _ = self.tx_cmd.send(Cmd::Extensao(packet));
            return;
        }
        if let Ok(mut e) = self.estado.lock() {
            if e.em_sessao.is_some() && e.extensoes_saida.len() < 64 {
                e.extensoes_saida.push_back(packet);
            }
        }
    }

    fn define_sync_clipboard(&mut self, habilitada: bool) {
        if self.clipboard_sync == habilitada {
            return;
        }
        self.clipboard_sync = habilitada;
        self.clipboard_pending = None;
        self.clipboard_last = None;
        if !habilitada {
            self.clipboard_receiver = social::ReceptorClipboard::default();
        }
        self.clipboard_status = if habilitada {
            "Sincronização ligada; ativa nos dois PCs para trocar texto.".into()
        } else {
            "Sincronização de texto desligada.".into()
        };
        if let Err(e) = clipboard::salva_preferencia(habilitada) {
            self.clipboard_status = format!("Não foi possível salvar a opção: {e}");
        }
        if self.transferencia_sessao_ativa {
            self.envia_extensao(social::clipboard_configuracao(habilitada));
            self.clipboard_config_next = Instant::now() + Duration::from_secs(1);
        }
    }

    fn verifica_atualizacao(&mut self) {
        if self.atualizacao_ocupada {
            return;
        }
        self.atualizacao_ocupada = true;
        self.atualizacao_release = None;
        self.atualizacao_status = "Verificando atualizações…".into();
        let tx = self.atualizacao_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(atualizador::EventoAtualizacao::Verificado(
                atualizador::verifica(),
            ));
        });
    }

    fn baixa_atualizacao(&mut self) {
        if self.atualizacao_ocupada {
            return;
        }
        let Some(release) = self.atualizacao_release.clone() else {
            return;
        };
        self.atualizacao_ocupada = true;
        self.atualizacao_status = format!("Baixando a Build {}…", release.build);
        let tx = self.atualizacao_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(atualizador::EventoAtualizacao::Baixado(atualizador::baixa(
                &release,
            )));
        });
    }

    fn atualiza_atualizador(&mut self) {
        while let Ok(evento) = self.atualizacao_rx.try_recv() {
            self.atualizacao_ocupada = false;
            match evento {
                atualizador::EventoAtualizacao::Verificado(Ok(Some(release))) => {
                    self.atualizacao_status = format!(
                        "silli {} · Build {} disponível",
                        release.versao, release.build
                    );
                    self.atualizacao_release = Some(release);
                }
                atualizador::EventoAtualizacao::Verificado(Ok(None)) => {
                    self.atualizacao_status =
                        "Nenhuma atualização assinada mais recente disponível.".into();
                    self.atualizacao_release = None;
                }
                atualizador::EventoAtualizacao::Verificado(Err(e)) => {
                    self.atualizacao_status = format!("Não foi possível verificar: {e}");
                    self.atualizacao_release = None;
                }
                atualizador::EventoAtualizacao::Baixado(Ok(path)) => {
                    self.atualizacao_status =
                        "Download verificado. Abrindo o instalador do Windows…".into();
                    match atualizador::abre_instalador(&path) {
                        Ok(()) => self.atualizacao_status = "Instalador aberto. Conclua a atualização na janela do Windows.".into(),
                        Err(e) => self.atualizacao_status = format!("O download passou na verificação, mas o Windows não abriu o instalador: {e}"),
                    }
                }
                atualizador::EventoAtualizacao::Baixado(Err(e)) => {
                    self.atualizacao_status = format!("Falha ao baixar a atualização: {e}");
                }
            }
        }
    }

    fn atualiza_transferencias(&mut self, ctx: &egui::Context) {
        let viewer = self.c.painel.lock().map(|p| p.autenticada).unwrap_or(false);
        let host = self
            .estado
            .lock()
            .map(|e| e.em_sessao.is_some())
            .unwrap_or(false)
            && !viewer;
        let ativa = viewer || host;
        if ativa && !self.transferencia_sessao_ativa {
            self.transferencia_sessao_ativa = true;
            self.clipboard_peer_sync = false;
            self.clipboard_pending = None;
            self.clipboard_last = None;
            self.clipboard_receiver = social::ReceptorClipboard::default();
            self.clipboard_poll_at = Instant::now();
            self.clipboard_config_next = Instant::now();
        } else if !ativa && self.transferencia_sessao_ativa {
            self.transferencia_sessao_ativa = false;
            self.clipboard_peer_sync = false;
            self.clipboard_pending = None;
            self.clipboard_last = None;
            self.clipboard_receiver = social::ReceptorClipboard::default();
            self.transferencia_pedido_visto = None;
            self.c.transferencias.lock().unwrap().reset();
            self.c.clipboard_packets.lock().unwrap().clear();
        }
        let mut entrada = self
            .c
            .clipboard_packets
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if host {
            entrada.extend(
                self.estado
                    .lock()
                    .map(|mut e| std::mem::take(&mut e.extensoes))
                    .unwrap_or_default(),
            );
        }
        let mut saida = Vec::new();
        {
            let mut transfer = self.c.transferencias.lock().unwrap();
            for packet in &entrada {
                if transferencia::le(packet).is_some() {
                    saida.extend(transfer.receber(packet));
                }
            }
            saida.extend(transfer.tick());
        }

        let mut clipboard_ack = Vec::new();
        for packet in entrada {
            if host && papel::le(&packet) == Some(papel::Pacote::Pede) {
                self.estado.lock().unwrap().pede_papel = true;
                continue;
            }
            match social::le(&packet) {
                Some(social::Pacote::ClipboardConfiguracao { habilitada }) => {
                    self.clipboard_peer_sync = habilitada;
                    if !habilitada {
                        self.clipboard_pending = None;
                        self.clipboard_last = None;
                    }
                    self.clipboard_status = if habilitada && self.clipboard_sync {
                        "Os dois PCs permitem sincronizar texto.".into()
                    } else if habilitada {
                        "O outro PC permite; ative a opção aqui para enviar ou receber texto."
                            .into()
                    } else {
                        "A sincronização de texto está desligada no outro PC.".into()
                    };
                }
                Some(social::Pacote::ClipboardParte { .. })
                    if self.clipboard_sync && self.clipboard_peer_sync && ativa =>
                {
                    if let Some((id, texto)) = self.clipboard_receiver.recebe(&packet) {
                        if let Some(texto) = texto {
                            let igual = clipboard::le_texto().as_deref() == Some(texto.as_str());
                            if igual || clipboard::grava_texto(&texto) {
                                self.clipboard_last = Some(texto);
                                if let Some(ack) = self.clipboard_receiver.confirma(id) {
                                    clipboard_ack.push(ack);
                                }
                                self.clipboard_status =
                                    "Texto recebido da outra área de transferência.".into();
                            } else {
                                self.clipboard_status = "O Windows não liberou a área de transferência; tentando novamente.".into();
                            }
                        } else if let Some(ack) = self.clipboard_receiver.ack_duplicado(id) {
                            clipboard_ack.push(ack);
                        }
                    }
                }
                Some(social::Pacote::ClipboardAck { id })
                    if self.clipboard_sync && self.clipboard_peer_sync =>
                {
                    if self.clipboard_pending.as_ref().is_some_and(|p| p.0 == id) {
                        self.clipboard_pending = None;
                        self.clipboard_status = "Texto copiado e confirmado no outro PC.".into();
                    }
                }
                _ => {}
            }
        }
        saida.extend(clipboard_ack);

        if ativa {
            let now = Instant::now();
            if now >= self.clipboard_config_next {
                saida.push(social::clipboard_configuracao(self.clipboard_sync));
                self.clipboard_config_next = now + Duration::from_secs(1);
            }
            if self.clipboard_sync
                && self.clipboard_peer_sync
                && self.clipboard_pending.is_none()
                && now >= self.clipboard_poll_at
            {
                self.clipboard_poll_at = now + Duration::from_millis(250);
                if let Some(texto) = clipboard::le_texto() {
                    if self.clipboard_last.as_deref() != Some(texto.as_str()) {
                        let id = self.clipboard_next_id;
                        self.clipboard_next_id = self.clipboard_next_id.wrapping_add(1);
                        if let Some(pacotes) = social::clipboard(id, &texto) {
                            self.clipboard_last = Some(texto);
                            self.clipboard_pending = Some((id, pacotes.clone(), now, 1));
                            saida.extend(pacotes);
                        }
                    }
                }
            }
            let mut reenviar = None;
            let mut falhou = false;
            if let Some((_, pacotes, enviado, tentativas)) = self.clipboard_pending.as_mut() {
                if enviado.elapsed() >= Duration::from_millis(500) {
                    if *tentativas >= 12 {
                        falhou = true;
                    } else {
                        reenviar = Some(pacotes.clone());
                        *enviado = now;
                        *tentativas += 1;
                    }
                }
            }
            if falhou {
                self.clipboard_status = "O outro PC não confirmou o texto; confira se a opção está ligada nos dois lados.".into();
                self.clipboard_pending = None;
            }
            if let Some(pacotes) = reenviar {
                saida.extend(pacotes);
            }
        } else {
            self.clipboard_pending = None;
            self.clipboard_peer_sync = false;
        }
        for packet in saida {
            self.envia_extensao(packet);
        }
        let state = self.c.transferencias.lock().unwrap().estado();
        if let Some(oferta) = &state.oferta {
            if self.transferencia_pedido_visto != Some(oferta.id) {
                self.transferencia_pedido_visto = Some(oferta.id);
                self.transfer_aberto = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
            }
        }
        if state.ativa {
            ctx.request_repaint_after(Duration::from_millis(8));
        } else if self.transfer_aberto {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if ativa {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn configura_senha_acesso(&mut self, valor: &str) {
        self.senha_conferida = false;
        let nova = valor.trim().to_string();
        if !nova.is_empty() && nova.chars().count() < 12 {
            self.aviso_opcoes =
                "Use pelo menos 12 caracteres; deixe vazio para exigir aceite manual.".into();
            return;
        }
        if nova.len() > 128 {
            self.aviso_opcoes = "A senha aceita até 128 bytes.".into();
            return;
        }
        let resultado = if servico::instalado() {
            servico::define_senha(&nova)
        } else {
            let mut cfg = self.cfg.clone();
            cfg.senha = nova.clone();
            cfg.salva()
        }
        .and_then(|()| config::confere_senha_gravada(&nova));
        match resultado {
            Ok(()) => {
                self.cfg.senha = nova.clone();
                if let Ok(mut estado) = self.estado.lock() {
                    if !servico::instalado() {
                        estado.senha = nova.clone();
                    }
                    estado.senha_configurada = !nova.is_empty();
                }
                self.nova_senha_acesso.clear();
                self.mostrar_senha_atual = false;
                self.senha_conferida = true;
                self.aviso_opcoes = if nova.is_empty() {
                    "Senha removida e conferida. Cada pedido precisará ser aceito neste PC.".into()
                } else {
                    let n = nova.chars().count();
                    format!(
                        "Senha salva e conferida ({n} caracteres). Quem acessar este PC usa ela a partir de agora."
                    )
                };
            }
            Err(e) => self.aviso_opcoes = format!("Não foi possível salvar a senha: {e}"),
        }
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
                        self.manda(Ev::Botao {
                            botao: i as u8,
                            desce: false,
                        });
                    }
                }
            }
            self.tinha_foco = false;
            return;
        }
        self.tinha_foco = true;
        let (Some(r), (ow, oh)) = (self.rect_imagem, self.origem) else {
            return;
        };
        if ow == 0 {
            return;
        }
        let (pos, baixo, rodas, movimento_rel) = ctx.input(|i| {
            let rodas: Vec<(egui::MouseWheelUnit, egui::Vec2)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some((*unit, *delta)),
                    _ => None,
                })
                .collect();
            let movimento_rel = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseMoved(delta) => Some(*delta),
                    _ => None,
                })
                .fold(egui::Vec2::ZERO, |total, delta| total + delta);
            let b = [
                egui::PointerButton::Primary,
                egui::PointerButton::Secondary,
                egui::PointerButton::Middle,
            ]
            .map(|b| i.pointer.button_down(b));
            (i.pointer.latest_pos(), b, rodas, movimento_rel)
        });
        let dentro = pos.is_some_and(|p| {
            r.contains(p)
                && !barra.is_some_and(|b| b.contains(p))
                && !self.chat_rect.is_some_and(|b| b.contains(p))
        });
        if self.cursor_grab_aplicado {
            let dx = movimento_rel
                .x
                .round()
                .clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            let dy = movimento_rel
                .y
                .round()
                .clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            if dx != 0 || dy != 0 {
                self.manda(Ev::MoveRel { dx, dy });
            }
        } else if let (Some(p), true) = (pos, dentro) {
            let fx = ((p.x - r.min.x) / r.width()).clamp(0.0, 0.9999);
            let fy = ((p.y - r.min.y) / r.height()).clamp(0.0, 0.9999);
            let xy = ((fx * ow as f32) as u16, (fy * oh as f32) as u16);
            if self.ultima_pos != Some(xy) {
                self.ultima_pos = Some(xy);
                self.manda(Ev::Move { x: xy.0, y: xy.1 });
            }
        }
        let mouse_valido = dentro || self.cursor_grab_aplicado;
        for i in 0..3 {
            if baixo[i] != self.botoes[i] {
                if baixo[i] && !mouse_valido {
                    continue; // clique que começou fora da imagem (na barra) não vai pro outro lado
                }
                self.botoes[i] = baixo[i];
                win::marca_botao(i as u8, baixo[i]);
                self.manda(Ev::Botao {
                    botao: i as u8,
                    desce: baixo[i],
                });
            }
        }
        if mouse_valido {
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
        self.atualiza_atualizador();
        if self.atualizacao_ocupada {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // O X só minimiza no app de verdade (fechar deixaria este PC inacessível).
        let sessao_ativa = self
            .c
            .painel
            .lock()
            .map(|p| p.par.is_some())
            .unwrap_or(false);
        if (self.fecha_minimiza || sessao_ativa)
            && !self.sair
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.pedido_de_acesso(&ctx);
        self.atualiza_transferencias(&ctx);
        if win::pediu_tela_cheia() {
            self.alterna_tela_cheia(&ctx);
        }

        let (monitor, monitores, par, status, aviso) = {
            let p = self.c.painel.lock().unwrap();
            (
                p.monitor,
                p.monitores,
                p.par,
                p.status.clone(),
                p.aviso.clone(),
            )
        };
        let (video_w, video_h) = {
            let f = self.c.video.lock().unwrap();
            (f.width, f.height)
        };
        let has_video = video_w > 0 && video_h > 0;
        if has_video {
            self.origem = (video_w, video_h);
        }
        let captura_teclado = par.is_some() && !self.chat_input_focado;
        win::captura(captura_teclado);
        if par.is_some() && !captura_teclado {
            win::solta_tudo();
        }
        if win::pediu_monitor() && par.is_some() && monitores > 1 {
            self.manda(Ev::Controle {
                cmd: CMD_MONITOR,
                arg: ((monitor + 1) % monitores) as u16,
            });
        }
        if par.is_some() && win::pediu_captura_mouse() {
            self.mouse_capturado = !self.mouse_capturado;
            self.captura_aviso_ate = if self.mouse_capturado {
                ctx.input(|i| i.time) + 3.0
            } else {
                0.0
            };
            self.ultima_pos = None;
        }

        let Some(par) = par else {
            if self.tela_cheia {
                self.alterna_tela_cheia(&ctx);
            }
            self.mouse_capturado = false;
            self.base_da_barra = 0.0;
            self.atualiza_captura_mouse(&ctx, false);
            self.tela_inicial(ui, &aviso);
            self.janela_chat(&ctx);
            self.janela_transferencia(&ctx);
            return;
        };

        let agora = ctx.input(|i| i.time);
        let ponteiro = ctx.input(|i| i.pointer.latest_pos());
        let mut barra_rect: Option<egui::Rect> = None;
        if !self.tela_cheia {
            let moldura = egui::Frame::new()
                .fill(tema::cor().superficie)
                .inner_margin(egui::Margin::symmetric(12, 11));
            let r = egui::Panel::top("barra")
                .frame(moldura)
                .show(ui, |ui| self.barra(ui, monitor, monitores, par, &status));
            barra_rect = Some(r.response.rect);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
            .show(ui, |ui| {
                let area = ui.max_rect();
                if let Some(erro) = self.nv12.erro() {
                    self.rect_imagem = None;
                    ui.centered_and_justified(|ui| {
                        let aviso = "Falha ao desenhar o vídeo. Abra Mais opções e Diagnóstico.";
                        ui.label(tema::texto(aviso).color(tema::SOBRE_PRETO))
                            .on_hover_text(erro);
                    });
                } else if has_video {
                    let (ow, oh) = (self.origem.0 as f32, self.origem.1 as f32);
                    let e = (area.width() / ow).min(area.height() / oh);
                    let r = egui::Rect::from_center_size(
                        area.center(),
                        egui::vec2((ow * e).round(), (oh * e).round()),
                    );
                    self.nv12.paint(ui.painter(), r, self.c.video.clone());
                    self.rect_imagem = Some(r);
                } else {
                    self.rect_imagem = None;
                    let txt = if aviso.is_empty() {
                        "Recebendo a primeira imagem…".to_string()
                    } else {
                        aviso.clone()
                    };
                    ui.painter().text(
                        area.center(),
                        egui::Align2::CENTER_CENTER,
                        txt,
                        egui::FontId::proportional(16.0),
                        tema::SOBRE_PRETO,
                    );
                }
            });
        if self.tela_cheia && !self.mouse_capturado {
            // Barra flutuante: aparece quando o mouse encosta no topo, some 2 s depois de sair dela.
            if ponteiro.is_some_and(|p| p.y <= 4.0) {
                self.barra_ate = agora + 2.0;
            }
            if agora < self.barra_ate || egui::Popup::is_any_open(&ctx) {
                let r = egui::Area::new(egui::Id::unique("barra_flutuante"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 0.0))
                    .show(&ctx, |ui| {
                        let tela = ui.ctx().content_rect().width();
                        tema::painel().inner_margin(8).show(ui, |ui| {
                            ui.set_width((tela - 48.0).min(1232.0));
                            self.barra(ui, monitor, monitores, par, &status)
                        })
                    });
                let rect = r.response.rect;
                if ponteiro.is_some_and(|p| rect.expand(8.0).contains(p)) {
                    self.barra_ate = agora + 2.0;
                }
                barra_rect = Some(rect);
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if self.mouse_capturado && ctx.input(|i| i.time) < self.captura_aviso_ate {
            egui::Area::new(egui::Id::unique("mouse-capturado-aviso"))
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -18.0))
                .show(&ctx, |ui| {
                    tema::painel().inner_margin(16).show(ui, |ui| {
                        ui.label(tema::texto("Mouse capturado · Ctrl+Alt+L para liberar"));
                    });
                });
        }
        self.base_da_barra = barra_rect.map_or(0.0, |r| r.bottom());
        self.atualiza_captura_mouse(&ctx, true);
        self.entrada(&ctx, barra_rect, !egui::Popup::is_any_open(&ctx));
        self.janela_chat(&ctx);
        self.janela_transferencia(&ctx);
    }
}

impl Drop for AppSilli {
    fn drop(&mut self) {
        if let Some(ctx) = self.c.ctx.get() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(
                egui::viewport::CursorGrab::None,
            ));
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(true));
        }
        win::captura(false);
        win::solta_tudo();
    }
}

#[cfg(test)]
mod testes_tentativa {
    use super::*;

    #[test]
    fn espera_sucesso_e_queda() {
        let mut p = Painel::default();
        assert!(!p.acompanha(false), "parada: nada muda");
        assert!(p.acompanha(true));
        assert_eq!(p.tentativa, Tentativa::Conectando);
        assert!(!p.acompanha(true), "só avisa quando muda");
        p.autenticada = true;
        p.acompanha(true);
        assert_eq!(p.tentativa, Tentativa::Parada);
        p.caiu();
        p.acompanha(false);
        assert_eq!(p.tentativa, Tentativa::Interrompida);
        p.acompanha(true);
        assert_eq!(p.tentativa, Tentativa::Conectando, "tentar novamente");
    }

    #[test]
    fn falha_nao_vira_queda_e_encerrar_nao_vira_falha() {
        let mut p = Painel::default();
        p.acompanha(true);
        p.caiu(); // caiu antes de autenticar
        p.acompanha(false);
        assert_eq!(p.tentativa, Tentativa::Falhou);

        // Cancelar, como no `Cmd::Encerrar`.
        p.acompanha(true);
        p.tentativa = Tentativa::Parada;
        p.acompanha(false);
        assert_eq!(p.tentativa, Tentativa::Parada);

        // O outro PC encerrou por vontade própria.
        p.autenticada = true;
        p.acompanha(true);
        p.autenticada = false;
        p.acompanha(false);
        assert_eq!(p.tentativa, Tentativa::Parada);
    }
}

#[cfg(test)]
mod testes_tela {
    use super::*;

    /// O número do build aparece em três lugares; o da atualização manda (Build 22 saiu com
    /// "Build 21" em Configurações porque um deles ficou para trás).
    #[test]
    fn titulo_e_configuracoes_mostram_o_build_da_atualizacao() {
        let b = atualizador::BUILD_ATUAL;
        assert!(TITULO_APP.ends_with(&format!("Build {b}")), "{TITULO_APP}");
        assert!(VERSAO.ends_with(&format!("Build\u{a0}{b}")), "{VERSAO}");
        let v = env!("CARGO_PKG_VERSION");
        assert!(TITULO_APP.contains(v) && VERSAO.contains(v));
    }

    /// Tira fotos da tela inicial e da barra da sessão com dados inventados. A janela fica fora dos
    /// monitores e sem foco; `APPDATA` aponta para a pasta das fotos, então nada real é lido ou mudado:
    /// $env:SILLI_TESTE_FOTOS='pasta'; cargo test -p silli fotos_da_tela -- --ignored
    #[test]
    #[ignore = "abre uma janela (fora dos monitores)"]
    fn fotos_da_tela() {
        use winit_any_thread::sem_exigir_thread_principal;
        let pasta = std::path::PathBuf::from(std::env::var_os("SILLI_TESTE_FOTOS").expect("pasta"));
        std::env::set_var("APPDATA", &pasta);
        let exemplos = [
            (606_330_449, "CASA-PC", "PC de casa", "Casa", true),
            (928_314_641, "ana @ NOTEBOOK", "", "", false),
            (599_702_925, "SERVIDOR-01", "", "Trabalho", true),
            (111_222_333, "SERVIDOR", "Um nome bem comprido que não cabe inteiro no cartão", "Trabalho", false),
        ];
        let lista = exemplos.map(|(codigo, nome, apelido, pasta, senha)| recentes::Recente {
            codigo,
            nome: nome.into(),
            apelido: apelido.into(),
            pasta: pasta.into(),
            qualidade: 0,
            quando: 1_796_000_000,
            senha: senha.then(|| "inventada".into()),
        });
        // Papéis de parede inventados (nada do PC de quem roda o teste aparece nas fotos).
        for (codigo, de, para) in [
            (599_702_925, [0x38u8, 0x0F, 0x32], [0xFFu8, 0x51, 0x59]),
            (606_330_449, [0x21, 0x60, 0x48], [0xFF, 0xF1, 0x95]),
        ] {
            let papel = pasta.join(format!("papel-{codigo}.png"));
            image::RgbImage::from_fn(1920, 1080, |x, y| {
                let t = (x + y) as f32 / (1920.0 + 1080.0);
                image::Rgb(std::array::from_fn(|i| {
                    (f32::from(de[i]) + (f32::from(para[i]) - f32::from(de[i])) * t) as u8
                }))
            })
            .save(&papel)
            .unwrap();
            let jpeg = papel::miniatura(&papel).unwrap();
            recentes::grava(&recentes::previa(codigo), &jpeg).unwrap();
        }
        recentes::salva_pastas(&["Clientes".into()]).unwrap();

        // Cada cena: nome da foto, tamanho da janela e o que muda antes dela.
        type Muda = fn(&mut AppSilli);
        fn inicial(app: &mut AppSilli, tentativa: Tentativa, aviso: &str) {
            let mut p = app.c.painel.lock().unwrap();
            p.par = None;
            p.tentativa = tentativa;
            p.aviso = aviso.into();
        }
        fn sessao(app: &mut AppSilli) {
            let mut p = app.c.painel.lock().unwrap();
            p.tentativa = Tentativa::Parada;
            p.aviso.clear();
            p.par = Some("187.77.224.189:47900".parse().unwrap());
            p.autenticada = true;
            p.monitores = 2;
            p.status = "D3D11VA · 60 qps (~16.7 ms/quadro) · 4.6 Mbps · rede 3/9 ms".into();
            p.pede_qualidade(Some(606_330_449), 3);
            p.qualidade_confirmada = Some(3);
        }
        fn ctx(app: &AppSilli) -> &egui::Context {
            app.c.ctx.get().unwrap()
        }
        const CENAS: [(&str, [f32; 2], Muda); 26] = [
            ("inicial-1280", [1280.0, 760.0], |_| {}),
            ("inicial-1920", [1920.0, 1040.0], |_| {}),
            ("claro-1280", [1280.0, 760.0], |a| tema::define_escuro(ctx(a), false)),
            ("config-claro-1280", [1280.0, 1300.0], |a| a.configuracoes = true),
            ("config-1280", [1280.0, 1300.0], |a| tema::define_escuro(ctx(a), true)),
            ("foco-1280", [1280.0, 760.0], |a| {
                a.configuracoes = false;
                a.campo_codigo = "606 330 449".into();
            }),
            ("conectando-1280", [1280.0, 760.0], |a| {
                a.campo_codigo = "606 330 449".into();
                inicial(a, Tentativa::Conectando, "procurando 606 330 449 na rede local…");
            }),
            ("queda-1280", [1280.0, 760.0], |a| {
                a.ultima_conexao = Some((606_330_449, String::new(), false));
                inicial(a, Tentativa::Interrompida, "sessão encerrada");
            }),
            ("senha-360", [360.0, 1000.0], |a| {
                let aviso = aperto::texto_resposta(aperto::SENHA_ERRADA);
                inicial(a, Tentativa::Falhou, aviso);
            }),
            ("inicial-360", [360.0, 3300.0], |a| {
                a.campo_codigo.clear();
                inicial(a, Tentativa::Parada, "");
                let mut e = a.estado.lock().unwrap();
                e.codigo = 599_702_925;
                e.situacao = "pronto para receber acesso".into();
                let nome = "alguém com um nome bem comprido @ NOTEBOOK";
                e.em_sessao = Some(("10.0.0.5:47801".parse().unwrap(), nome.into()));
            }),
            ("pedido-360", [360.0, 760.0], |a| {
                a.pedido_visto = 1; // não traz a janela para a frente
                a.estado.lock().unwrap().pedido = Some(anfitriao::PedidoAceite {
                    nome: "ana @ NOTEBOOK".into(),
                    de: "10.0.0.5:47801".parse().unwrap(),
                    id: 1,
                });
            }),
            ("sessao-1280", [1280.0, 500.0], |a| {
                let mut e = a.estado.lock().unwrap();
                e.pedido = None;
                e.em_sessao = None;
                drop(e);
                sessao(a);
            }),
            ("menu-1280", [1280.0, 500.0], |_| {}),
            ("menu-fechado-1280", [1280.0, 500.0], |_| {}),
            ("sessao-mais-1280", [1280.0, 760.0], |a| {
                a.abre_mais = true;
                a.chat_aberto = true;
            }),
            ("sessao-360", [360.0, 760.0], |a| {
                a.abre_mais = false;
                a.chat_aberto = false;
            }),
            ("sessao-mais-360", [360.0, 760.0], |a| a.abre_mais = true),
            // Janela média: monitor, qualidade e tela cheia à vista; chat, arquivos e som no "Mais".
            ("sessao-mais-960", [960.0, 560.0], |a| a.abre_mais = true),
            // Para o README: as quatro conexões numa linha, sem nada aberto.
            ("vitrine-escuro", [1280.0, 720.0], |a| {
                a.abre_mais = false;
                inicial(a, Tentativa::Parada, "");
                a.campo_codigo.clear();
                a.codigo_conferido = false;
                let mut e = a.estado.lock().unwrap();
                e.em_sessao = None;
                e.senha_configurada = true;
                drop(e);
                for r in a.c.recentes.lock().unwrap().iter_mut() {
                    r.pasta.clear();
                }
                a.conexoes = conexoes::Conexoes::default();
            }),
            ("vitrine-claro", [1280.0, 720.0], |a| tema::define_escuro(ctx(a), false)),
            // Alguém errou a senha deste PC: o aviso na coluna e, travado, o desbloqueio.
            ("senhas-erradas-1280", [1280.0, 760.0], |a| {
                tema::define_escuro(ctx(a), true);
                let mut e = a.estado.lock().unwrap();
                let agora = std::time::Instant::now();
                e.falhas.lock().unwrap().extend([agora; 3]);
                e.ultima_falha = "murilo @ NOTE".into();
            }),
            ("bloqueado-360", [360.0, 1000.0], |a| {
                let e = a.estado.lock().unwrap();
                e.falhas.lock().unwrap().extend([std::time::Instant::now(); 2]);
            }),
            ("config-nao-salva-1280", [1280.0, 1300.0], |a| {
                a.configuracoes = true;
                a.nova_senha_acesso = "murilo12345678".into();
            }),
            ("config-salva-1280", [1280.0, 1300.0], |a| {
                a.nova_senha_acesso.clear();
                a.senha_conferida = true;
                a.aviso_opcoes = "Senha salva e conferida (14 caracteres). Quem acessar este PC usa ela a partir de agora.".into();
            }),
            ("primeiro-uso-1280", [1280.0, 760.0], |a| {
                a.configuracoes = false;
                a.c.recentes.lock().unwrap().clear();
                let mut e = a.estado.lock().unwrap();
                e.falhas.lock().unwrap().clear();
                e.anfitriao_ativo = true;
                e.senha_configurada = true;
            }),
            ("primeiro-uso-420", [420.0, 760.0], |_| {}),
        ];

        struct Fotografo {
            app: AppSilli,
            pasta: std::path::PathBuf,
            quadro: usize,
            _canais: (mpsc::Receiver<Ev>, mpsc::Receiver<Cmd>),
        }
        const POR_CENA: usize = 40;
        impl eframe::App for Fotografo {
            /// Clique no menu de qualidade, Esc para fechar e Tab até o botão Conectar.
            fn raw_input_hook(&mut self, _: &egui::Context, entrada: &mut egui::RawInput) {
                let tecla = |key, pressed| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                };
                // A janela de teste nunca é ativada, mas o foco só aparece em janela ativa.
                entrada.focused = true;
                let passo = self.quadro % POR_CENA;
                let cena = CENAS.get(self.quadro / POR_CENA).map(|c| c.0);
                match (cena, passo) {
                    (Some("foco-1280"), 10..22) => {
                        let vez = passo % 2 == 0;
                        entrada.events.push(tecla(egui::Key::Tab, vez));
                    }
                    (Some("menu-1280"), 10..14) => {
                        let pos = egui::pos2(845.0, 34.0);
                        entrada.events.push(egui::Event::PointerMoved(pos));
                        if passo >= 12 {
                            entrada.events.push(egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: passo == 12,
                                modifiers: Default::default(),
                            });
                        }
                    }
                    (Some("menu-fechado-1280"), 2 | 3) => {
                        entrada.events.push(tecla(egui::Key::Escape, passo == 2));
                    }
                    (Some("menu-fechado-1280"), 5) => {
                        entrada.events.push(egui::Event::PointerGone);
                    }
                    _ => {}
                }
            }

            fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
                let ctx = ui.ctx().clone();
                let (cena, passo) = (self.quadro / POR_CENA, self.quadro % POR_CENA);
                self.quadro += 1;
                if let Some((nome, tamanho, muda)) = CENAS.get(cena) {
                    if passo == 0 {
                        muda(&mut self.app);
                        let tamanho = egui::vec2(tamanho[0], tamanho[1]);
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(tamanho));
                    } else if passo == POR_CENA - 10 {
                        let arquivo = self.pasta.join(format!("{nome}.png"));
                        ctx.request_screenshot(move |foto| {
                            let bytes = foto.pixels.iter().flat_map(|p| p.to_array()).collect();
                            let (w, h) = (foto.size[0] as u32, foto.size[1] as u32);
                            let foto = image::RgbaImage::from_raw(w, h, bytes).unwrap();
                            foto.save(arquivo).unwrap();
                        });
                    }
                } else if cena == CENAS.len() && passo == 0 {
                    self.app.c.painel.lock().unwrap().par = None;
                    self.app.sair = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                self.app.ui(ui, frame);
                ctx.request_repaint_after(Duration::from_millis(20));
            }
        }

        let mut opcoes = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1280.0, 760.0])
                .with_decorations(false)
                .with_position([-9000.0, -9000.0])
                .with_active(false)
                .with_taskbar(false),
            ..Default::default()
        };
        sem_exigir_thread_principal(&mut opcoes);
        eframe::run_native(
            "Silli (fotos de teste)",
            opcoes,
            Box::new(move |cc| {
                let c: Arc<Compartilhado> = Arc::default();
                let _ = c.ctx.set(cc.egui_ctx.clone());
                tema::aplica(&cc.egui_ctx);
                *c.recentes.lock().unwrap() = lista.to_vec();
                let ((tx_ev, rx_ev), (tx_cmd, rx_cmd)) = (mpsc::channel(), mpsc::channel());
                let cfg = Config {
                    codigo: 123_456_789,
                    dono: [0; 16],
                    senha: String::new(),
                    identidade: [1; 32],
                    pontos: vec![],
                };
                let app = AppSilli::new(c, tx_ev, tx_cmd, Arc::default(), true, cfg);
                Ok(Box::new(Fotografo {
                    app,
                    pasta,
                    quadro: 0,
                    _canais: (rx_ev, rx_cmd),
                }))
            }),
        )
        .unwrap();
    }

    mod winit_any_thread {
        /// Os testes rodam fora da thread principal.
        pub fn sem_exigir_thread_principal(opcoes: &mut eframe::NativeOptions) {
            use eframe::EventLoopBuilderHook;
            use winit::platform::windows::EventLoopBuilderExtWindows;
            let gancho: EventLoopBuilderHook = Box::new(|b| {
                b.with_any_thread(true);
            });
            opcoes.event_loop_builder = Some(gancho);
        }
    }
}
