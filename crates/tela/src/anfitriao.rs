//! O lado ACESSADO: captura a tela, comprime, manda e aplica mouse/teclado.
//! Também o "anfitrião": fica registrado no ponto de encontro e atende quem chama pelo código.

use crate::aperto::{self, Identidade};
use crate::config::Config;
use crate::entrada::{
    le_entrada, pacote_ack, CanalRecebe, Ev, CMD_AUDIO, CMD_CTRL_ALT_DEL, CMD_DESCONECTAR,
    CMD_CONTROLE, CMD_DIAGNOSTICO_ENTRADA, CMD_MONITOR, CMD_QUALIDADE,
};
use crate::registro;

use crate::rtp::Codec;
use crate::util::{abre, candidato_local, resolve};

use crate::win;
use silli_ponto::{Msg, EM_USO, OK};
use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::relogio::agora_us;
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
    /// Relata a cadência DXGI e o custo de codificação nos testes locais.
    pub medir_estagios: bool,
}

impl Default for CfgCaptura {
    fn default() -> Self {
        Self {
            fps: 60,
            mbps: 20.0,
            fatias: 6,
            codec: Codec::H264,
            encoders: vec!["mf-d3d11", "mf", "openh264"],
            medir_estagios: true,
        }
    }
}

fn injetor_para(monitor: u32) -> Option<win::Injetor> {
    match win::monitor_da_saida(monitor) {
        Some(r) => {
            println!(
                "  monitor {}: {}x{} em ({}, {}) no desktop",
                monitor + 1,
                r.w,
                r.h,
                r.x,
                r.y
            );
            match win::Injetor::novo(r) {
                Ok(injetor) => Some(injetor),
                Err(e) => {
                    crate::registro::conexao(&format!(
                        "não foi possível iniciar a thread de mouse/teclado: {e}"
                    ));
                    None
                }
            }
        }
        None => {
            eprintln!(
                "aviso: não achei o monitor {} pelo DXGI — mouse/teclado desligados",
                monitor + 1
            );
            None
        }
    }
}

pub fn config_emissor(mbps: f64) -> ConfigEmissor {
    // O ritmo nunca pode ficar abaixo da taxa do codificador. Nas qualidades baixas ele também não
    // desce demais: um quadro-chave tem uns 180 KB e travaria a imagem se saísse devagar.
    let mbps = mbps.max(5.0);
    ConfigEmissor {
        inicial_bps: mbps * 1.5e6,
        min_bps: mbps * 1.2e6,
        max_bps: mbps * 2.5e6,
        ritmo: 3.0,
        perda_sim: 0.0,
        perda_rajada: 1,
        pular_acima_ms: None,
    }
}

/// Transport and authenticated input stay alive independently of capture. A lock,
/// UAC prompt or display reset recreates capture without ending the session.
pub fn sessao(
    mut em: Emissor,
    mut cfg: CfgCaptura,
    monitor_inicial: u32,
    segundos: f64,
    parar: &AtomicBool,
    estado: Option<Arc<Mutex<EstadoAnfitriao>>>,
) -> io::Result<()> {
    let mut monitor = monitor_inicial.min(win::conta_monitores().max(1) - 1);
    let mut video = Some(crate::video_host::Worker::start(cfg.clone(), monitor));
    let mut retry = Instant::now();
    let mut injetor = injetor_para(monitor);
    let (mut w, mut h) = win::monitor_da_saida(monitor)
        .map(|r| (r.w as u16, r.h as u16))
        .unwrap_or((1920, 1080));
    let audio_state = estado.clone();
    let som = crate::audio::Host::new(move |status| {
        if let Some(e) = &audio_state {
            if let Ok(mut e) = e.lock() {
                e.audio_status = status;
            }
        }
    });
    let mut canal = CanalRecebe::default();
    let inicio = Instant::now();
    let mut print = Instant::now();
    let (mut frames, mut inputs, mut bytes) = (0u32, 0u32, em.bytes_enviados);
    let mut chat_id = u32::from_le_bytes(crate::config::aleatorio::<4>());
    let mut chat_pendente: VecDeque<(u32, String, Instant, u8)> = VecDeque::new();
    let mut chat_vistos: VecDeque<u32> = VecDeque::new();
    let mut telemetria_enviada = String::new();
    let mut proximo_diagnostico_entrada: Option<Instant> = None;
    // Modo gamer: some (e desconecta do Windows) junto com a sessão.
    let mut manete: Option<crate::manete::Manete> = None;
    loop {
        em.bombeia()?;
        for packet in som.drain() {
            em.envia_cru(&packet);
        }
        let pacotes = estado
            .as_ref()
            .and_then(|e| {
                e.lock()
                    .ok()
                    .map(|mut e| std::mem::take(&mut e.extensoes_saida))
            })
            .unwrap_or_default();
        for packet in pacotes.into_iter().take(64) {
            if em.cifrado() && crate::social::eh_extensao(&packet) {
                em.envia_cru(&packet);
            }
        }
        let mensagens = estado
            .as_ref()
            .and_then(|e| e.lock().ok().map(|mut e| std::mem::take(&mut e.chat_saida)))
            .unwrap_or_default();
        for texto in mensagens {
            if !em.cifrado() || chat_pendente.len() >= 64 {
                continue;
            }
            let id = chat_id;
            chat_id = chat_id.wrapping_add(1);
            if let Some(packet) = crate::social::chat(id, &texto) {
                let texto = crate::social::le(&packet)
                    .and_then(|p| match p {
                        crate::social::Pacote::Chat { texto, .. } => Some(texto),
                        _ => None,
                    })
                    .unwrap_or_default();
                em.envia_cru(&packet);
                chat_pendente.push_back((id, texto, Instant::now(), 1));
            }
        }
        let mut switch = None;
        let mut pede_qualidade = None;
        let mut pede_controle: Option<bool> = None;
        while let Some(b) = em.outros.pop_front() {
            if em.cifrado() {
                match crate::social::le(&b) {
                    Some(crate::social::Pacote::Chat { id, texto }) => {
                        em.envia_cru(&crate::social::chat_ack(id));
                        if !chat_vistos.contains(&id) {
                            chat_vistos.push_back(id);
                            while chat_vistos.len() > 128 {
                                chat_vistos.pop_front();
                            }
                            if let Some(e) = &estado {
                                if let Ok(mut e) = e.lock() {
                                    crate::social::registra(&mut e.chat, false, texto);
                                }
                            }
                        }
                        continue;
                    }
                    Some(crate::social::Pacote::ChatAck { id }) => {
                        chat_pendente.retain(|p| p.0 != id);
                        continue;
                    }
                    Some(_) => {}
                    None => {}
                }
                if crate::social::eh_extensao(&b) {
                    if let Some(e) = &estado {
                        if let Ok(mut e) = e.lock() {
                            if e.extensoes.len() < 64 {
                                e.extensoes.push_back(b);
                            }
                        }
                    }
                    continue;
                }
            }
            if let Some((seq, evs)) = le_entrada(&b) {
                let (novos, ack) = canal.recebe(seq, &evs);
                for ev in novos {
                    match ev {
                        Ev::Controle {
                            cmd: CMD_MONITOR,
                            arg,
                        } => switch = Some(arg as u32),
                        Ev::Controle {
                            cmd: CMD_QUALIDADE,
                            arg,
                        } => pede_qualidade = Some(arg),
                        Ev::Controle {
                            cmd: CMD_AUDIO,
                            arg,
                        } => som.configure(arg),
                        Ev::Controle {
                            cmd: CMD_DIAGNOSTICO_ENTRADA,
                            ..
                        } if em.cifrado() => proximo_diagnostico_entrada = Some(Instant::now()),
                        Ev::Controle {
                            cmd: CMD_CTRL_ALT_DEL,
                            ..
                        } => {
                            let text=match crate::servico::ctrl_alt_del(){Ok(())=>"Ctrl+Alt+Del solicitado ao Windows".to_string(),Err(_)=>"Ctrl+Alt+Del não autorizado pela política do Windows. A política da empresa precisa permitir a sequência via serviço.".into()};
                            em.envia_cru(&crate::servico::mensagem(&text));
                        }
                        Ev::Controle {
                            cmd: CMD_DESCONECTAR,
                            ..
                        } => {
                            em.envia_cru(&pacote_ack(ack));
                            return Ok(());
                        }
                        Ev::Controle {
                            cmd: CMD_CONTROLE,
                            arg,
                        } => pede_controle = Some(arg != 0),
                        Ev::Manete {
                            botoes,
                            gatilhos,
                            eixos,
                        } => {
                            if let Some(m) = &mut manete {
                                m.atualiza(botoes, gatilhos, eixos);
                            }
                        }
                        Ev::Controle { .. } => {}
                        ev => {
                            if let Some(inj) = &mut injetor {
                                inj.aplica(ev, w, h);
                                inputs += 1;
                            }
                        }
                    }
                }
                em.envia_cru(&pacote_ack(ack));
            }
        }
        if proximo_diagnostico_entrada.is_some_and(|t| Instant::now() >= t) {
            let resultado = injetor.as_ref().map_or(
                win::EstadoEntrada::InjetorIndisponivel,
                win::Injetor::estado,
            );
            em.envia_cru(&crate::servico::mensagem(&format!(
                "ENTRADA:{}",
                resultado.texto()
            )));
            proximo_diagnostico_entrada = Some(Instant::now() + Duration::from_secs(1));
        }
        if let Some(liga) = pede_controle {
            use crate::controle::Situacao;
            let situacao = match (liga, manete.is_some()) {
                (false, _) => {
                    manete = None;
                    Situacao::Desligado
                }
                (true, true) => Situacao::Pronto,
                (true, false) => match crate::manete::Manete::liga() {
                    Ok(m) => {
                        manete = Some(m);
                        Situacao::Pronto
                    }
                    Err(s) => s,
                },
            };
            if let Situacao::SemDriver | Situacao::Erro(_) = &situacao {
                crate::registro::conexao(&format!("modo gamer: {situacao:?}"));
            }
            let msg = crate::servico::mensagem(&crate::controle::mensagem(&situacao));
            for _ in 0..3 {
                em.envia_cru(&msg);
            }
        }
        if let Some(m) = &mut manete {
            m.confere(Instant::now());
        }
        if let Some((arg, n)) =
            pede_qualidade.and_then(|arg| crate::qualidade::nivel(arg).map(|n| (arg, n)))
        {
            if (cfg.mbps, cfg.fps) != (n.mbps, n.fps) {
                (cfg.mbps, cfg.fps) = (n.mbps, n.fps);
                let novo = config_emissor(n.mbps);
                (em.ctl.min_bps, em.ctl.max_bps) = (novo.min_bps, novo.max_bps);
                em.ctl.alvo_bps = novo.inicial_bps;
                // O Windows só deixa uma captura por monitor: dá tempo de a atual soltar a dela.
                video = None;
                retry = Instant::now() + Duration::from_millis(150);
                telemetria_enviada.clear();
            }
            let msg = crate::servico::mensagem(&crate::qualidade::confirmacao(arg));
            for _ in 0..3 {
                em.envia_cru(&msg);
            }
        }
        if let Some(next) = switch.filter(|&m| m < win::conta_monitores().max(1) && m != monitor) {
            monitor = next;
            video = None;
            retry = Instant::now();
            injetor = injetor_para(monitor);
            telemetria_enviada.clear();
        }
        if let Some(v) = &video {
            if let Ok(status) = v.status.lock() {
                if !status.is_empty() && *status != telemetria_enviada {
                    let msg = format!("VIDEO:{status}");
                    em.envia_cru(&crate::servico::mensagem(&msg));
                    telemetria_enviada = status.clone();
                }
            }
            while let Ok(frame) = v.frames.try_recv() {
                (w, h) = (frame.width, frame.height);
                em.envia_quadro(&frame.packet, agora_us());
                frames += 1;
            }
            if v.thread.is_finished() {
                video = None;
                retry = Instant::now() + Duration::from_millis(300);
            }
        }
        if video.is_none() && Instant::now() >= retry {
            video = Some(crate::video_host::Worker::start(cfg.clone(), monitor));
            injetor = injetor_para(monitor);
        }
        if em.cifrado() {
            let agora = Instant::now();
            for (id, texto, enviado, tentativas) in &mut chat_pendente {
                if enviado.elapsed() >= Duration::from_millis(350) && *tentativas < 20 {
                    if let Some(packet) = crate::social::chat(*id, texto) {
                        em.envia_cru(&packet);
                    }
                    *enviado = agora;
                    *tentativas += 1;
                }
            }
            chat_pendente.retain(|p| p.3 < 20 || p.2.elapsed() < Duration::from_secs(7));
        } else {
            chat_pendente.clear();
        }
        if parar.load(Ordering::Relaxed) || crate::servico::parando() {
            for _ in 0..3 {
                em.envia_cru(&aperto::pacote_resposta(aperto::ENCERRADO));
            }
            return Ok(());
        }
        if segundos > 0.0 && inicio.elapsed().as_secs_f64() >= segundos {
            return Ok(());
        }
        if agora_us().saturating_sub(em.ultimo_contato_us) > 5_000_000 {
            return Ok(());
        }
        if print.elapsed() >= Duration::from_secs(1) {
            let retorno = em.ultimo_retorno.unwrap_or_default();
            println!(
                "  {}s: {} qps, {:.1} Mbps, {} entradas, {} perdidos",
                inicio.elapsed().as_secs(),
                frames,
                (em.bytes_enviados - bytes) as f64 * 8.0 / 1e6,
                inputs,
                retorno.perdidos
            );
            (frames, inputs, bytes) = (0, 0, em.bytes_enviados);
            em.rtts.clear();
            print = Instant::now();
        }
        if em.folga_us() > 1500 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

// ---------------------------------------------------------------- aperto de mão (lado acessado)

/// Tentativas de senha erradas (pra bloquear quem tenta adivinhar).
pub type Falhas = Arc<Mutex<VecDeque<Instant>>>;
pub const MAX_FALHAS: usize = 5;
pub const JANELA_FALHAS: Duration = Duration::from_secs(600);

/// Senhas erradas nos últimos 10 min (as mais velhas saem da conta).
pub fn tentativas_recentes(f: &Falhas) -> usize {
    let Ok(mut f) = f.lock() else { return 0 };
    while f.front().is_some_and(|t| t.elapsed() > JANELA_FALHAS) {
        f.pop_front();
    }
    f.len()
}

fn bloqueado(f: &Falhas) -> bool {
    tentativas_recentes(f) >= MAX_FALHAS
}

/// Quem está diante do PC libera o acesso por senha na hora (a contagem zera).
pub fn desbloqueia(e: &mut EstadoAnfitriao) {
    if let Ok(mut f) = e.falhas.lock() {
        f.clear();
    }
    e.ultima_falha.clear();
}

fn manda_resposta(em: &mut Emissor, r: u8) {
    for _ in 0..3 {
        em.envia_cru(&aperto::pacote_resposta(r));
    }
}

/// Faz o aperto de mão. Some(nome de quem entrou) com a cifra já ligada; None = não entrou.
pub fn aperto_de_mao(
    em: &mut Emissor,
    id: &Identidade,
    codigo: u32,
    senha: &str,
    estado: &Arc<Mutex<EstadoAnfitriao>>,
    falhas: &Falhas,
    aceitar_tudo: bool,
    prazo: Duration,
) -> io::Result<Option<String>> {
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
        if let Some(p) =
            std::iter::from_fn(|| em.outros.pop_front()).find_map(|b| aperto::le_pedido(&b))
        {
            break p;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let nome = if pedido.nome.is_empty() {
        "(sem nome)".to_string()
    } else {
        pedido.nome.clone()
    };

    let (cifra, modo) = match pedido.modo {
        aperto::MODO_SENHA => {
            if bloqueado(falhas) {
                manda_resposta(em, aperto::BLOQUEADO);
                registro::anota(par, &nome, "senha", "BLOQUEADO (tentativas erradas demais)");
                return Ok(None);
            }
            if !d.confere_senha(&pedido, senha) {
                falhas.lock().unwrap().push_back(Instant::now());
                if let Ok(mut e) = estado.lock() {
                    e.ultima_falha = nome.clone();
                }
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
                    e.pedido = Some(PedidoAceite {
                        nome: nome.clone(),
                        de: par,
                        id: pid,
                    });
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
    /// A senha é mantida pelo anfitrião e não enviada à janela do usuário via IPC.
    pub senha_configurada: bool,
    /// O agente abriu o socket UDP e está pronto para ser encontrado.
    pub anfitriao_ativo: bool,
    /// Texto curto pra tela inicial ("pronto", "sem contato com o ponto de encontro"…).
    pub situacao: String,
    /// Quem está acessando agora (endereço, nome).
    pub em_sessao: Option<(SocketAddr, String)>,
    pub audio_status: String,
    /// Histórico efêmero da sessão atual; nunca grava mensagens no disco.
    pub chat: VecDeque<crate::social::LinhaChat>,
    /// Mensagens escritas na janela do anfitrião, aguardando o loop de rede.
    pub chat_saida: VecDeque<String>,
    /// Pacotes de extensão recebidos e escritos pelo Silli aberto na sessão do usuário.
    pub extensoes: VecDeque<Vec<u8>>,
    pub extensoes_saida: VecDeque<Vec<u8>>,
    /// A janela achou um pedido de prévia na fila (quem responde é `papel::vigia`).
    pub pede_papel: bool,
    /// Alguém pediu pra entrar sem senha: a janela pergunta.
    pub pedido: Option<PedidoAceite>,
    /// Resposta da janela: (id do pedido, aceitou?).
    pub decisao: Option<(u64, bool)>,
    /// A janela pediu pra encerrar o acesso em andamento.
    pub encerrar: Arc<AtomicBool>,
    /// Senhas erradas recentes (bloqueia em `MAX_FALHAS`); a janela mostra e pode zerar.
    pub falhas: Falhas,
    /// Nome de quem errou a senha por último (vazio = ninguém desde o último desbloqueio).
    pub ultima_falha: String,
    /// A janela pediu pra desbloquear (só no modo serviço; vai pelo IPC).
    pub desbloquear: bool,
}

/// Usa o mapeamento UDP já anunciado ao ponto de encontro para iniciar a sessão.
fn conecta_chamada(
    sock_registrado: &UdpSocket,
    candidatos: &[SocketAddr],
    cfg: ConfigEmissor,
    limite: Duration,
) -> io::Result<Emissor> {
    // try_clone mantém a porta/mapeamento anunciado ao ponto de encontro.
    Emissor::conecta_algum(sock_registrado.try_clone()?, candidatos, cfg, limite)
}

/// Registra o código a cada 5 s e atende uma sessão por vez pelo mesmo socket.
pub fn roda(
    mut cfg: Config,
    estado: Arc<Mutex<EstadoAnfitriao>>,
    cap: CfgCaptura,
    aceitar_tudo: bool,
) {
    let atualiza = |f: &dyn Fn(&mut EstadoAnfitriao)| {
        if let Ok(mut e) = estado.lock() {
            f(&mut e);
        }
    };
    atualiza(&|e| {
        e.codigo = cfg.codigo;
        e.senha = cfg.senha.clone();
        e.senha_configurada = !cfg.senha.trim().is_empty();
        e.situacao = "procurando o ponto de encontro…".into();
    });
    let chave = Identidade::de_semente(cfg.identidade).publica();
    let pontos_cfg = cfg.pontos.clone();
    let (tx_pontos, rx_pontos) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let pontos: Vec<_> = pontos_cfg
            .iter()
            .filter_map(|p| resolve(p, silli_ponto::PORTA_PADRAO))
            .collect();
        let _ = tx_pontos.send(pontos);
    });
    let mut pontos = Vec::new();
    let liga = |porta| abre(SocketAddr::from(([0, 0, 0, 0], porta)), 4 << 20, 256 << 10);
    let (sock, local_ativo) = match liga(silli_ponto::PORTA_LAN) {
        Ok(sock) => (sock, true),
        Err(erro) => {
            registro::conexao(&format!("descoberta LAN indisponível: {erro}"));
            let Ok(sock) = liga(0) else { return };
            (sock, false)
        }
    };
    atualiza(&|e| {
        e.anfitriao_ativo = true;
        if local_ativo {
            e.situacao = "pronto na rede local".into();
        }
    });
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let porta = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    registro::conexao(&format!(
        "anfitrião: socket de registro e sessão UDP {porta}"
    ));
    let mut ultimo_registro: Option<Instant> = None;
    let mut ultima_resposta: Option<Instant> = None;
    let mut atendidos: HashSet<u32> = HashSet::new();
    let mut redes = crate::lan::SubRedes::locais();
    let mut oferta: Option<(SocketAddr, u32, Instant)> = None;
    let mut ultima_oferta: Option<Instant> = None;
    let mut sessao_em_andamento: Option<std::thread::JoinHandle<()>> = None;
    let falhas: Falhas = estado
        .lock()
        .map(|e| e.falhas.clone())
        .unwrap_or_default();
    let mut buf = [0u8; 1500];

    loop {
        if let Ok(resolvidos) = rx_pontos.try_recv() {
            pontos = resolvidos;
            ultimo_registro = None;
        }
        if crate::servico::parando() {
            estado
                .lock()
                .unwrap()
                .encerrar
                .store(true, Ordering::Relaxed);
            if let Some(worker) = sessao_em_andamento.take() {
                let _ = worker.join();
            }
            atualiza(&|e| e.anfitriao_ativo = false);
            return;
        }
        if sessao_em_andamento
            .as_ref()
            .is_some_and(|s| s.is_finished())
        {
            if sessao_em_andamento.take().unwrap().join().is_err() {
                atualiza(&|e| {
                    e.em_sessao = None;
                    e.pedido = None;
                    e.situacao = "sessão interrompida; pronto para receber acesso".into();
                });
            }
            // O transporte usa nonblocking no mesmo socket. Restaura o modo do registro.
            let _ = sock.set_nonblocking(false);
            let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
        }
        // A cada 5 s: além de manter o código no ar, isso mantém aberto o caminho no NAT por onde a
        // CHAMADA chega. Medido em 05/11: o NAT da rede esqueceu o caminho em menos de ~12 s.
        if ultimo_registro.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            if local_ativo {
                redes = crate::lan::SubRedes::locais();
            }
            for p in &pontos {
                let locais = candidato_local(*p, porta);
                let _ = sock.send_to(
                    &Msg::Registra {
                        codigo: cfg.codigo,
                        dono: cfg.dono,
                        chave,
                        locais,
                    }
                    .bytes(),
                    p,
                );
            }
            ultimo_registro = Some(Instant::now());
            if sessao_em_andamento.is_none()
                && (ultima_resposta.is_some_and(|t| t.elapsed() > Duration::from_secs(20))
                    || pontos.is_empty())
            {
                atualiza(&|e| {
                    e.situacao = if local_ativo {
                        "pronto na rede local"
                    } else {
                        "sem contato com o ponto de encontro"
                    }
                    .into()
                });
            }
        }
        // Durante a sessão, somente o transporte recebe neste socket. O registro continua enviando
        // os heartbeats acima, mas não pode roubar OLA_RESP, autenticação ou entrada do par.
        if sessao_em_andamento.is_some() {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let Ok((n, de)) = sock.recv_from(&mut buf) else {
            continue;
        };
        let (pedido, lista, local) = match Msg::le(&buf[..n]) {
            Some(Msg::ProcuraLan { codigo, pedido })
                if local_ativo && codigo == cfg.codigo && redes.contem_par(de) =>
            {
                let ativa = oferta.filter(|(_, _, t)| t.elapsed() < crate::lan::ESPERA);
                if ativa.is_none_or(|(p, id, _)| p == de && id == pedido)
                    && ultima_oferta.is_none_or(|t| t.elapsed() >= crate::lan::REPETE / 2)
                {
                    let agora = Instant::now();
                    oferta = ativa.or(Some((de, pedido, agora)));
                    ultima_oferta = Some(agora);
                    let _ = sock.send_to(
                        &Msg::EncontradoLan {
                            codigo,
                            pedido,
                            chave,
                        }
                        .bytes(),
                        de,
                    );
                }
                continue;
            }
            Some(Msg::ChamadaLan { codigo, pedido })
                if local_ativo
                    && codigo == cfg.codigo
                    && oferta.is_some_and(|(p, id, t)| {
                        p == de && id == pedido && t.elapsed() < crate::lan::ESPERA
                    }) =>
            {
                oferta = None;
                (pedido, vec![de], true)
            }
            Some(Msg::Registrado {
                situacao: OK,
                publico,
            }) if pontos.contains(&de) => {
                if ultima_resposta.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    println!(
                        "anfitrião: código {} registrado (o ponto me vê como {publico})",
                        silli_ponto::formata_codigo(cfg.codigo)
                    );
                }
                ultima_resposta = Some(Instant::now());
                atualiza(&|e| e.situacao = "pronto para receber acesso".into());
                continue;
            }
            Some(Msg::Registrado {
                situacao: EM_USO, ..
            }) if pontos.contains(&de) => {
                // Código de outro PC: sorteia outro e registra de novo.
                cfg.codigo = crate::config::gera_codigo();
                let _ = cfg.salva();
                let c = cfg.codigo;
                atualiza(&|e| e.codigo = c);
                ultimo_registro = None;
                continue;
            }
            Some(Msg::Chamada {
                codigo,
                pedido,
                candidatos,
            }) if codigo == cfg.codigo && pontos.contains(&de) => {
                if !atendidos.insert(pedido) {
                    continue;
                }
                (
                    pedido,
                    candidatos.into_iter().map(SocketAddr::V4).collect(),
                    false,
                )
            }
            _ => continue,
        };
        println!("anfitrião: chamada (pedido {pedido}) — tentando {lista:?}");
        registro::conexao(&format!(
            "anfitrião: chamada {pedido}; porta {porta}; candidatos {lista:?}"
        ));
        let socket_sessao = match sock.try_clone() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("anfitrião: não duplicou o socket registrado: {e}");
                continue;
            }
        };
        let senha = estado
            .lock()
            .map(|e| e.senha.clone())
            .unwrap_or_else(|_| cfg.senha.clone());
        let (estado2, cap2, cod, semente, falhas2) = (
            estado.clone(),
            cap.clone(),
            cfg.codigo,
            cfg.identidade,
            falhas.clone(),
        );
        atualiza(&|e| e.situacao = "abrindo conexão direta…".into());
        sessao_em_andamento = Some(std::thread::spawn(move || {
            let marca = |s: String, quem: Option<(SocketAddr, String)>| {
                if let Ok(mut e) = estado2.lock() {
                    e.situacao = s;
                    e.em_sessao = quem;
                }
            };
            let r = (|| -> io::Result<()> {
                let mut em = conecta_chamada(
                    &socket_sessao,
                    &lista,
                    config_emissor(cap2.mbps),
                    if local {
                        Duration::from_millis(400)
                    } else {
                        Duration::from_secs(6)
                    },
                )?;
                let par = em.par();
                registro::conexao(&format!("anfitrião: transporte conectado a {par}"));
                marca(format!("{par} está tentando entrar…"), None);
                let id = Identidade::de_semente(semente);
                let Some(nome) = aperto_de_mao(
                    &mut em,
                    &id,
                    cod,
                    &senha,
                    &estado2,
                    &falhas2,
                    aceitar_tudo,
                    if local {
                        Duration::from_millis(700)
                    } else {
                        Duration::from_secs(8)
                    },
                )?
                else {
                    return Ok(());
                };
                if let Ok(mut e) = estado2.lock() {
                    e.chat.clear();
                    e.chat_saida.clear();
                    e.extensoes.clear();
                    e.extensoes_saida.clear();
                }
                let parar = estado2.lock().unwrap().encerrar.clone();
                parar.store(false, Ordering::Relaxed);
                marca(
                    format!("{nome} ({par}) está acessando este PC"),
                    Some((par, nome.clone())),
                );
                let r = sessao(em, cap2, 0, 0.0, &parar, Some(estado2.clone()));
                registro::anota(par, &nome, "-", "saiu");
                r
            })();
            if let Err(e) = r {
                registro::conexao(&format!("anfitrião: sessão terminou com erro: {e}"));
                println!("anfitrião: sessão terminou com erro: {e}");
            }
            marca("pronto para receber acesso".into(), None);
        }));
    }
}

#[cfg(test)]
mod testes_conexao {
    use super::*;
    use silli_transporte::pacote::{le_ola, OLA, OLA_RESP, SONDA_NAT};
    use silli_transporte::receptor::{EventoRx, Receptor};
    use std::sync::mpsc;

    #[test]
    fn transporte_cifrado_continua_vivo_sem_captura_por_mais_de_dois_segundos() {
        use silli_transporte::cifra::Cifra;
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let local = socket.local_addr().unwrap();
        let mut rx = Receptor::new(socket);
        let host = std::thread::spawn(move || {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            let mut em = Emissor::conecta(socket, local, ConfigEmissor::default()).unwrap();
            em.ativa_cifra(Cifra::nova([3; 32], [4; 32]));
            // No encoders: capture cannot produce a first frame. Heartbeats must still run.
            sessao(
                em,
                CfgCaptura {
                    encoders: vec![],
                    ..Default::default()
                },
                0,
                3.2,
                &AtomicBool::new(false),
                None,
            )
            .unwrap();
        });
        let start = Instant::now();
        let mut connected = false;
        while start.elapsed() < Duration::from_secs(4) && !host.is_finished() {
            for event in rx.passo(Duration::from_millis(10)).unwrap() {
                match event {
                    EventoRx::NovaSessao(_, _) => {
                        connected = true;
                        rx.prepara_cifra(Cifra::nova([4; 32], [3; 32]));
                    }
                    EventoRx::FimSessao(_) => panic!("captura indisponível derrubou a sessão"),
                    _ => {}
                }
            }
        }
        host.join().unwrap();
        assert!(connected);
        assert!(rx.cifrado());
        assert!(rx.sessao.is_some());
    }

    /// Sessão de verdade neste PC (captura, codificador, cifra e prévia), sem rede externa:
    /// cargo test --release -p silli troca_qualidade_ao_vivo -- --ignored --nocapture
    #[test]
    #[ignore = "captura a tela deste PC (só na memória) por uns 15 s"]
    fn troca_qualidade_ao_vivo() {
        use crate::entrada::{le_ack, CanalEnvio};
        use crate::{papel, qualidade};
        use silli_transporte::cifra::Cifra;
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let local = socket.local_addr().unwrap();
        let mut rx = Receptor::new(socket);
        let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::default();
        estado.lock().unwrap().em_sessao = Some((local, "teste".into()));
        papel::vigia(estado.clone());
        let host = std::thread::spawn(move || {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            let cfg = CfgCaptura::default();
            let mut em = Emissor::conecta(socket, local, config_emissor(cfg.mbps)).unwrap();
            em.ativa_cifra(Cifra::nova([3; 32], [4; 32]));
            sessao(em, cfg, 0, 14.0, &AtomicBool::new(false), Some(estado)).unwrap();
        });
        let mut canal = CanalEnvio::default();
        let mut previa = papel::Recebe::default();
        let mut jpeg = None;
        let (inicio, mut etapa, mut pediu) = (Instant::now(), 0u16, Instant::now());
        let (mut confirmadas, mut quadros) = (Vec::new(), 0);
        let (mut ultimo_quadro, mut maior_pausa) = (None::<Instant>, Duration::ZERO);
        let mut quadros_por_etapa = Vec::new();
        while inicio.elapsed() < Duration::from_secs(16) && !host.is_finished() {
            // A cada 3 s troca: Alta, Média, Econômica e de volta à Máxima.
            if inicio.elapsed() > Duration::from_secs(3 * (u64::from(etapa) + 1)) && etapa < 4 {
                etapa += 1;
                quadros_por_etapa.push((quadros, maior_pausa));
                (quadros, maior_pausa) = (0, Duration::ZERO);
                canal.empurra(Ev::Controle {
                    cmd: CMD_QUALIDADE,
                    arg: etapa % 4,
                });
                // Nível desconhecido não muda nada nem é confirmado.
                canal.empurra(Ev::Controle {
                    cmd: CMD_QUALIDADE,
                    arg: 99,
                });
                canal.empurra(Ev::Controle {
                    cmd: CMD_QUALIDADE,
                    arg: etapa % 4,
                });
            }
            if rx.cifrado() && jpeg.is_none() && pediu.elapsed() > Duration::from_secs(1) {
                rx.envia_ao_par(&papel::pede());
                pediu = Instant::now();
            }
            if let Some(p) = canal.pacote(agora_us()) {
                rx.envia_ao_par(&p);
            }
            for ev in rx.passo(Duration::from_millis(1)).unwrap() {
                match ev {
                    EventoRx::NovaSessao(..) => rx.prepara_cifra(Cifra::nova([4; 32], [3; 32])),
                    EventoRx::Quadro(_) => {
                        quadros += 1;
                        if let Some(t) = ultimo_quadro.replace(Instant::now()) {
                            maior_pausa = maior_pausa.max(t.elapsed());
                        }
                    }
                    EventoRx::Outro(b) => {
                        if let Some(s) = le_ack(&b) {
                            canal.confirma(s);
                        } else if let Some(m) = crate::servico::le_mensagem(&b) {
                            if let Some(n) = qualidade::le_confirmacao(m) {
                                if confirmadas.last() != Some(&n) {
                                    confirmadas.push(n);
                                }
                            }
                        } else if let Some(papel::Pacote::Parte {
                            id,
                            indice,
                            total,
                            dados,
                        }) = papel::le(&b)
                        {
                            jpeg = jpeg.or(previa.parte(id, indice, total, dados));
                        }
                    }
                    EventoRx::FimSessao(_) if !host.is_finished() && etapa < 4 => {
                        panic!("a troca de qualidade derrubou a sessão")
                    }
                    _ => {}
                }
            }
        }
        host.join().unwrap();
        quadros_por_etapa.push((quadros, maior_pausa));
        eprintln!("quadros e maior pausa por etapa: {quadros_por_etapa:?}");
        eprintln!("prévia: {:?} bytes", jpeg.as_ref().map(Vec::len));
        assert_eq!(confirmadas, [Some(1), Some(2), Some(3), Some(0)]);
        assert_eq!(quadros_por_etapa.len(), 5);
        for (quadros, pausa) in &quadros_por_etapa {
            assert!(*quadros > 15 && *pausa < Duration::from_millis(1500));
        }
        assert!(papel::abre(&jpeg.expect("prévia não chegou")).is_some());
    }

    /// Sessão real (captura, codificador e cifra) com perda em rajada simulada no anfitrião: sem
    /// pedir reenvio, quadros se perdem; pedindo, o NACK vai selado e o anfitrião reenvia.
    /// cargo test --release -p silli reenvio_ao_vivo -- --ignored --nocapture
    #[test]
    #[ignore = "captura a tela deste PC (só na memória) por uns 20 s"]
    fn reenvio_ao_vivo() {
        use silli_transporte::cifra::Cifra;
        fn rodada(pede_reenvio: bool) -> (u32, u32, u64, u64) {
            let socket =
                crate::util::abre("127.0.0.1:0".parse().unwrap(), 8 << 20, 1 << 20).unwrap();
            let local = socket.local_addr().unwrap();
            let mut rx = Receptor::new(socket);
            rx.pede_reenvio = pede_reenvio;
            let host = std::thread::spawn(move || {
                let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
                let cfg = CfgCaptura::default();
                let mut c = config_emissor(cfg.mbps);
                c.perda_sim = 0.01;
                c.perda_rajada = 6;
                let mut em = Emissor::conecta(socket, local, c).unwrap();
                em.ativa_cifra(Cifra::nova([3; 32], [4; 32]));
                sessao(em, cfg, 0, 8.0, &AtomicBool::new(false), None).unwrap();
            });
            let (mut quadros, mut perdidos) = (0u32, 0u32);
            let inicio = Instant::now();
            let mut fim = None;
            while inicio.elapsed() < Duration::from_secs(12) && fim.is_none() {
                for ev in rx.passo(Duration::from_millis(1)).unwrap() {
                    match ev {
                        EventoRx::NovaSessao(..) => rx.prepara_cifra(Cifra::nova([4; 32], [3; 32])),
                        EventoRx::Quadro(_) => quadros += 1,
                        EventoRx::Perdidos(n) => perdidos += n,
                        EventoRx::FimSessao(s) => {
                            fim = Some((s.mont.salvos_por_reenvio, s.nacks_enviados))
                        }
                        _ => {}
                    }
                }
            }
            host.join().unwrap();
            let s = rx.encerra();
            let (salvos, nacks) = fim
                .or(s.map(|s| (s.mont.salvos_por_reenvio, s.nacks_enviados)))
                .unwrap();
            eprintln!(
                "{}: {quadros} quadros · {perdidos} perdidos · {salvos} salvos por reenvio · {nacks} NACKs",
                if pede_reenvio { "com NACK" } else { "sem NACK" }
            );
            (quadros, perdidos, salvos, nacks)
        }
        let sem = rodada(false);
        let com = rodada(true);
        assert!(sem.0 > 50 && com.0 > 50, "a imagem tem de chegar nas duas");
        assert_eq!((sem.2, sem.3), (0, 0));
        assert!(sem.1 > 0, "a rajada precisa derrubar quadros sem NACK");
        assert_eq!(com.1, 0, "com NACK nenhum quadro se perde");
        assert!(com.2 > 0 && com.3 > 0);
    }

    #[test]
    fn conexao_preserva_endpoint_registrado_e_abre_filtro_do_receptor() {
        let ponto = UdpSocket::bind("127.0.0.1:0").unwrap();
        ponto
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let registrado = UdpSocket::bind("127.0.0.1:0").unwrap();
        registrado
            .send_to(b"registro", ponto.local_addr().unwrap())
            .unwrap();
        let mut buf = [0; 64];
        let (_, endpoint_registrado) = ponto.recv_from(&mut buf).unwrap();

        let socket_receptor = UdpSocket::bind("127.0.0.1:0").unwrap();
        let endpoint_receptor = socket_receptor.local_addr().unwrap();
        let mut receptor = Receptor::new(socket_receptor);
        let filtro = UdpSocket::bind("127.0.0.1:0").unwrap();
        filtro
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let endpoint_filtro = filtro.local_addr().unwrap();
        let (tx_bloqueou, rx_bloqueou) = mpsc::channel();
        let proxy = std::thread::spawn(move || {
            let mut aberto = false;
            let mut bloqueou_primeiro = false;
            let inicio = Instant::now();
            let mut buf = [0; 1500];
            while inicio.elapsed() < Duration::from_secs(3) {
                let Ok((n, de)) = filtro.recv_from(&mut buf) else {
                    continue;
                };
                if de == endpoint_receptor && &buf[..n] == SONDA_NAT {
                    aberto = true;
                } else if matches!(le_ola(&buf[..n]), Some((OLA, _))) {
                    // Um socket novo muda a origem e invalida o endereço visto no registro.
                    assert_eq!(de, endpoint_registrado, "a sessão trocou a porta anunciada");
                    if aberto {
                        filtro.send_to(&buf[..n], endpoint_receptor).unwrap();
                    } else if !bloqueou_primeiro {
                        bloqueou_primeiro = true;
                        tx_bloqueou.send(()).unwrap();
                    }
                } else if de == endpoint_receptor
                    && matches!(le_ola(&buf[..n]), Some((OLA_RESP, _)))
                {
                    assert!(aberto && bloqueou_primeiro);
                    filtro.send_to(&buf[..n], endpoint_registrado).unwrap();
                    return;
                }
            }
            panic!("negociação não atravessou o filtro UDP simulado");
        });

        let socket_sessao = registrado.try_clone().unwrap();
        let host = std::thread::spawn(move || {
            conecta_chamada(
                &socket_sessao,
                &[endpoint_filtro],
                ConfigEmissor::default(),
                Duration::from_secs(2),
            )
        });
        // Receber passivamente não abre o filtro; é preciso enviar pelo socket do receptor.
        rx_bloqueou.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(receptor.abre_caminhos(&[endpoint_filtro]), 1);
        let inicio = Instant::now();
        let mut conectou = false;
        while inicio.elapsed() < Duration::from_secs(2) && !conectou {
            conectou = receptor
                .passo(Duration::from_millis(20))
                .unwrap()
                .iter()
                .any(|ev| matches!(ev, EventoRx::NovaSessao(_, _)));
        }
        assert!(conectou);
        let emissor = host.join().unwrap().unwrap();
        assert_eq!(emissor.par(), endpoint_filtro);
        proxy.join().unwrap();
        assert_eq!(registrado.local_addr().unwrap(), endpoint_registrado);
    }
}
