//! Uma tentativa de conexão (e a sessão que sair dela), do lado de quem vê.
//! Segue a thread de rede do app do Windows: rede local → ponto de encontro → aperto de mão →
//! vídeo cifrado. Nada é entregue à tela antes de a cifra estar ativa.

use crate::aperto;
use crate::config::aleatorio;
use crate::controle::{self, Situacao};
use crate::entrada::{le_ack, CanalEnvio, Ev, CMD_AUDIO, CMD_CONTROLE, CMD_DESCONECTAR};
use crate::som::{self, Som};
use crate::texto::Texto;
use crate::quadro::{desembala, CabQuadro};
use crate::redes::SubRedes;
use silli_ponto::{formata_codigo, Msg};
use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use silli_transporte::receptor::{EventoRx, Receptor};
use silli_transporte::relogio::{agora_us, percentil};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const REPETE: Duration = Duration::from_millis(250);
const ESPERA_LAN: Duration = Duration::from_millis(850);
const ABERTURA_LAN: Duration = Duration::from_millis(1600);
const LIMITE_PONTO: Duration = Duration::from_secs(12);
/// Se a tela parar de consumir, a fila é descartada e recomeça num quadro-chave.
const MAX_FILA: usize = 60;
/// Mensagem do serviço e chat: mesmos números de `servico.rs` e `social.rs` do app do Windows.
const MENSAGEM: u8 = 13;
const CHAT: u8 = 14;
const CHAT_ACK: u8 = 15;
const MAX_CHAT: usize = 512;

#[derive(Clone, Debug)]
pub struct Pedido {
    pub codigo: u32,
    pub senha: String,
    /// Como este celular aparece no PC acessado.
    pub nome: String,
    pub pontos: Vec<String>,
    pub redes: SubRedes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fase {
    #[default]
    Procurando = 0,
    Autenticando = 1,
    Conectado = 2,
    Fim = 3,
}

/// Por que acabou. Só vale na fase `Fim`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motivo {
    #[default]
    Nenhum = 0,
    /// Alguém encerrou ou cancelou.
    Encerrada = 1,
    /// Não chegou a conectar.
    Falhou = 2,
    SenhaErrada = 3,
    /// Estava conectado e o PC parou de responder.
    Interrompida = 4,
}

/// Por que a conexão não abriu, do jeito que quem está no celular entende e sabe o que fazer.
pub fn falha_ao_abrir(sem_candidatos: bool, pc_calado: bool) -> &'static str {
    if sem_candidatos {
        "O ponto de encontro não respondeu. Confira a internet do celular."
    } else if pc_calado {
        "Achei o PC, mas ele não respondeu. Confira se o PC está ligado, com internet e com o silli aberto (se estiver, feche e abra o silli nele)."
    } else {
        "O PC respondeu, mas a conexão não abriu por esta rede. Tente outra (Wi-Fi ou dados móveis)."
    }
}

#[derive(Clone, Debug, Default)]
pub struct Estado {
    pub fase: Fase,
    pub motivo: Motivo,
    pub aviso: String,
    pub nome_pc: String,
    pub caminho: String,
    /// Mensagem avulsa do PC (chat, Ctrl+Alt+Del…); `recado_n` muda a cada uma.
    pub recado: String,
    pub recado_n: u32,
    /// Última qualidade que o PC confirmou (None = nenhuma; PC antigo nunca confirma).
    pub qualidade: Option<u8>,
    pub qps: u32,
    pub mbps: f64,
    pub atraso_ms: f64,
    pub perdidos: u32,
    /// O que o PC diz do som ("Áudio do sistema ativo"…); vazio = nada ainda.
    pub som: String,
    /// Situação do texto copiado (vazio = desligado neste celular).
    pub texto: String,
    /// Som: pacotes de 10 ms tocados e buracos cobertos pelo PLC.
    pub som_tocados: u64,
    pub som_preenchidos: u64,
    /// Modo gamer (ver `CONTROLE_*`) e, se o PC recusou, o motivo dele.
    pub controle: u8,
    pub controle_erro: String,
}

/// `Estado::controle`: desligado neste celular.
pub const CONTROLE_DESLIGADO: u8 = 0;
/// Pedido, sem resposta ainda (PC antigo nunca responde).
pub const CONTROLE_ESPERANDO: u8 = 1;
/// O controle de Xbox está plugado no PC: os comandos do controle passam.
pub const CONTROLE_PRONTO: u8 = 2;
/// Falta o driver ViGEmBus no PC.
pub const CONTROLE_SEM_DRIVER: u8 = 3;
/// O driver recusou (`Estado::controle_erro`).
pub const CONTROLE_ERRO: u8 = 4;

pub struct Quadro {
    pub cab: CabQuadro,
    pub dados: Vec<u8>,
}

#[derive(Default)]
struct Fila {
    quadros: VecDeque<Quadro>,
    tem_chave: bool,
    fechada: bool,
}

impl Fila {
    fn poe(&mut self, q: Quadro) {
        if q.cab.chave {
            // Atrasado: o quadro-chave permite pular o que ficou parado.
            if self.quadros.len() > 8 {
                self.quadros.clear();
            }
            self.tem_chave = true;
        } else if !self.tem_chave {
            return;
        } else if self.quadros.len() >= MAX_FILA {
            self.quadros.clear();
            self.tem_chave = false;
            return;
        }
        self.quadros.push_back(q);
    }
}

struct Comum {
    estado: Mutex<Estado>,
    fila: Mutex<Fila>,
    chegou: Condvar,
    /// O app quer o som do PC.
    ouvir: AtomicBool,
    som: Mutex<Som>,
    texto: Mutex<Texto>,
}

impl Default for Comum {
    fn default() -> Self {
        Self {
            estado: Mutex::default(),
            fila: Mutex::default(),
            chegou: Condvar::new(),
            ouvir: AtomicBool::new(false),
            som: Mutex::default(),
            texto: Mutex::new(Texto::novo(false, u32::from_le_bytes(aleatorio()))),
        }
    }
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Comum {
    fn aviso(&self, fase: Fase, s: impl Into<String>) {
        let mut e = trava(&self.estado);
        e.fase = fase;
        e.aviso = s.into();
    }

    fn motivo(&self, m: Motivo) {
        trava(&self.estado).motivo = m;
    }

    fn recado(&self, s: &str) {
        let mut e = trava(&self.estado);
        e.recado = limpa(s);
        e.recado_n = e.recado_n.wrapping_add(1);
    }
}

fn limpa(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(600).collect()
}

enum Cmd {
    Entrada(Ev),
    Encerrar,
    /// Mudou o `ouvir`: avisa o PC.
    Som,
}

pub struct Motor {
    c: Arc<Comum>,
    tx: mpsc::Sender<Cmd>,
}

impl Motor {
    pub fn conecta(pedido: Pedido) -> io::Result<Self> {
        let sock = abre()?;
        let c: Arc<Comum> = Arc::default();
        let (tx, rx) = mpsc::channel();
        let c2 = c.clone();
        std::thread::Builder::new()
            .name("silli-rede".into())
            .spawn(move || {
                let r = roda(sock, pedido, &c2, rx);
                {
                    let mut e = trava(&c2.estado);
                    if e.motivo == Motivo::Nenhum {
                        e.motivo = match (e.fase, r.is_ok()) {
                            (Fase::Conectado, true) => Motivo::Encerrada,
                            (Fase::Conectado, false) => Motivo::Interrompida,
                            _ => Motivo::Falhou,
                        };
                    }
                }
                let fim = r.unwrap_or_else(|e| format!("Falha na rede: {e}"));
                c2.aviso(Fase::Fim, fim);
                let mut f = trava(&c2.fila);
                f.quadros.clear();
                f.fechada = true;
                c2.chegou.notify_all();
            })?;
        Ok(Self { c, tx })
    }

    pub fn estado(&self) -> Estado {
        let mut e = trava(&self.c.estado).clone();
        e.texto = trava(&self.c.texto).situacao.clone();
        let s = trava(&self.c.som);
        (e.som_tocados, e.som_preenchidos) = (s.tocados, s.preenchidos);
        e
    }

    /// Liga ou desliga o som do PC no celular (o PC fica mudo enquanto o som vem para cá).
    pub fn ouvir(&self, sim: bool) {
        if self.c.ouvir.swap(sim, Ordering::Relaxed) != sim {
            if !sim {
                trava(&self.c.som).zera();
                trava(&self.c.estado).som.clear();
            }
            let _ = self.tx.send(Cmd::Som);
        }
    }

    /// Próximos 10 ms de som (i16 estéreo, 48 kHz). false = nada agora (toque silêncio).
    pub fn som(&self, saida: &mut [i16; som::AMOSTRAS]) -> bool {
        self.c.ouvir.load(Ordering::Relaxed) && trava(&self.c.som).tira(saida)
    }

    /// Contadores do som: (recebidos, tocados, preenchidos pelo PLC, descartados).
    pub fn medidas_som(&self) -> (u64, u64, u64, u64) {
        let s = trava(&self.c.som);
        (s.recebidos, s.tocados, s.preenchidos, s.descartados)
    }

    /// Liga ou desliga o texto copiado (só passa quando o PC também permite).
    pub fn texto(&self, sim: bool) {
        trava(&self.c.texto).liga(sim);
    }

    /// O app viu a área de transferência do celular mudar.
    pub fn copiou(&self, texto: String) {
        trava(&self.c.texto).copiou(texto);
    }

    /// Texto que veio do PC, para o app pôr na área de transferência (uma vez).
    pub fn texto_recebido(&self) -> Option<String> {
        trava(&self.c.texto).recebido.take()
    }

    pub fn entrada(&self, ev: Ev) {
        let _ = self.tx.send(Cmd::Entrada(ev));
    }

    /// Liga ou desliga o modo gamer (o PC pluga ou tira o controle de Xbox).
    pub fn controle(&self, liga: bool) {
        {
            let mut e = trava(&self.c.estado);
            e.controle = if liga {
                CONTROLE_ESPERANDO
            } else {
                CONTROLE_DESLIGADO
            };
            e.controle_erro.clear();
        }
        self.entrada(Ev::Controle {
            cmd: CMD_CONTROLE,
            arg: liga as u16,
        });
    }

    /// Estado do controle. Só passa depois que o PC disse que o controle está plugado: um PC
    /// antigo não conhece o evento.
    pub fn manete(&self, botoes: u16, gatilhos: u8, eixos: [i8; 4]) {
        if trava(&self.c.estado).controle == CONTROLE_PRONTO {
            self.entrada(Ev::Manete {
                botoes,
                gatilhos,
                eixos,
            });
        }
    }

    pub fn encerra(&self) {
        let _ = self.tx.send(Cmd::Encerrar);
    }

    /// Próximo quadro. Err(()) = a sessão acabou; Ok(None) = nada dentro do prazo.
    #[allow(clippy::result_unit_err)]
    pub fn quadro(&self, espera: Duration) -> Result<Option<Quadro>, ()> {
        let limite = Instant::now() + espera;
        let mut f = trava(&self.c.fila);
        loop {
            if let Some(q) = f.quadros.pop_front() {
                return Ok(Some(q));
            }
            if f.fechada {
                return Err(());
            }
            let falta = limite.saturating_duration_since(Instant::now());
            if falta.is_zero() {
                return Ok(None);
            }
            f = self
                .c
                .chegou
                .wait_timeout(f, falta)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// A tela perdeu o decodificador (ex.: girou): descarta e espera o próximo quadro-chave.
    pub fn recomeca_video(&self) {
        let mut f = trava(&self.c.fila);
        f.quadros.clear();
        f.tem_chave = false;
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        self.encerra();
    }
}

fn abre() -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = s.set_recv_buffer_size(8 << 20);
    let _ = s.set_send_buffer_size(1 << 20);
    s.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into())?;
    Ok(s.into())
}

fn resolve(txt: &str) -> Option<SocketAddr> {
    if let Ok(a) = txt.parse() {
        return Some(a);
    }
    let v4 = |mut i: std::vec::IntoIter<SocketAddr>| i.find(SocketAddr::is_ipv4);
    (txt, silli_ponto::PORTA_PADRAO)
        .to_socket_addrs()
        .ok()
        .and_then(v4)
        .or_else(|| txt.to_socket_addrs().ok().and_then(v4))
}

fn candidato_local(destino: SocketAddr, porta: u16) -> Vec<SocketAddrV4> {
    let local = UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.connect(destino)?;
        s.local_addr()
    });
    match local.map(|a| a.ip()) {
        Ok(IpAddr::V4(ip)) if !ip.is_unspecified() => vec![SocketAddrV4::new(ip, porta)],
        _ => Vec::new(),
    }
}

struct BuscaLan {
    destinos: Vec<SocketAddr>,
    oferta: Option<(SocketAddr, Instant)>,
    repetiu: bool,
}

impl BuscaLan {
    fn envia(&self, rx: &Receptor, codigo: u32, pedido: u32) {
        if let Some((par, _)) = self.oferta {
            rx.envia_para(&Msg::ChamadaLan { codigo, pedido }.bytes(), par);
        } else {
            let p = Msg::ProcuraLan { codigo, pedido }.bytes();
            for &d in &self.destinos {
                rx.envia_para(&p, d);
            }
        }
    }
}

/// Devolve o motivo do fim, pronto para mostrar.
fn roda(
    sock: UdpSocket,
    p: Pedido,
    c: &Comum,
    cmds: mpsc::Receiver<Cmd>,
) -> io::Result<String> {
    let porta = sock.local_addr()?.port();
    let broadcast = sock.set_broadcast(true).is_ok();
    let mut rx = Receptor::new(sock);
    let mut canal = CanalEnvio::default();
    let mut pontos: Vec<SocketAddr> = Vec::new();
    let mut pedido = u32::from_le_bytes(aleatorio());
    let comeco = Instant::now();
    let mut desde = comeco;
    let mut lan = Some(BuscaLan {
        destinos: if broadcast {
            p.redes.broadcasts()
        } else {
            Vec::new()
        },
        oferta: None,
        repetiu: false,
    });
    let mut candidatos: Vec<SocketAddr> = Vec::new();
    let mut ultima_sonda: Option<Instant> = None;
    let mut chave_pc: Option<[u8; 32]> = None;
    // O ponto de encontro avisou que o PC não respondeu à chamada (`PC_CALADO`).
    let mut pc_calado = false;
    let mut cache: Option<([u8; 16], Vec<u8>)> = None;
    let mut conectado = false;
    let mut chats: VecDeque<u32> = VecDeque::new();
    let (mut quadros, mut perdidos) = (0u32, 0u32);
    let mut prox_medida = comeco + Duration::from_secs(1);

    if let Some(b) = &lan {
        b.envia(&rx, p.codigo, pedido);
    }
    c.aviso(
        Fase::Procurando,
        format!("Procurando {}…", formata_codigo(p.codigo)),
    );

    loop {
        // Uma leitura do relógio por volta: aqui passa cada pacote do vídeo.
        let agora = Instant::now();
        let passou = |t: Instant| agora.saturating_duration_since(t);
        loop {
            match cmds.try_recv() {
                // Antes de autenticar não existe tela, então nada de toque ou tecla.
                Ok(Cmd::Entrada(ev)) => {
                    if conectado {
                        canal.empurra(ev);
                    }
                }
                Ok(Cmd::Som) => {
                    if conectado {
                        canal.empurra(Ev::Controle {
                            cmd: CMD_AUDIO,
                            arg: som::flags(c.ouvir.load(Ordering::Relaxed)),
                        });
                    }
                }
                Ok(Cmd::Encerrar) | Err(mpsc::TryRecvError::Disconnected) => {
                    c.motivo(Motivo::Encerrada);
                    despede(&mut rx, &mut canal)?;
                    return Ok("Sessão encerrada".into());
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }

        if !conectado && cache.is_none() {
            let vencida = lan.as_ref().is_some_and(|b| {
                let (t, prazo) = b
                    .oferta
                    .map_or((desde, ESPERA_LAN), |(_, t)| (t, ABERTURA_LAN));
                b.destinos.is_empty() || passou(t) >= prazo
            });
            if vencida {
                rx.encerra();
                lan = None;
                chave_pc = None;
                pontos = p.pontos.iter().filter_map(|t| resolve(t)).collect();
                if pontos.is_empty() {
                    return Ok("Sem internet ou ponto de encontro indisponível".into());
                }
                pedido = u32::from_le_bytes(aleatorio());
                desde = agora;
                for &ponto in &pontos {
                    let msg = Msg::Procura {
                        codigo: p.codigo,
                        pedido,
                        locais: candidato_local(ponto, porta),
                    };
                    rx.envia_para(&msg.bytes(), ponto);
                }
                c.aviso(
                    Fase::Procurando,
                    format!("Procurando {} pela internet…", formata_codigo(p.codigo)),
                );
            } else if let Some(b) = lan.as_mut() {
                let t = b.oferta.map_or(desde, |(_, t)| t);
                if !b.repetiu && rx.sessao.is_none() && passou(t) >= REPETE {
                    b.envia(&rx, p.codigo, pedido);
                    b.repetiu = true;
                }
            }
        }
        if rx.sessao.is_none() && lan.is_none() {
            if !candidatos.is_empty() && ultima_sonda.is_none_or(|t| passou(t) >= REPETE) {
                rx.abre_caminhos(&candidatos);
                ultima_sonda = Some(agora);
            }
            if passou(desde) > LIMITE_PONTO {
                return Ok(falha_ao_abrir(candidatos.is_empty(), pc_calado).into());
            }
        }

        // Só abre sessão depois de saber a identidade do PC; na rede local, só vinda do PC achado.
        let eventos = rx.passo_filtrado(Duration::from_millis(1), |de| {
            !conectado
                && match &lan {
                    Some(b) => b.oferta.is_some_and(|(par, _)| par.ip() == de.ip()),
                    None => chave_pc.is_some(),
                }
        })?;
        for ev in eventos {
            match ev {
                EventoRx::Externo(de, b) => match Msg::le(&b) {
                    Some(Msg::Encontrado {
                        pedido: n,
                        situacao,
                        chave,
                        candidatos: lista,
                    }) if lan.is_none()
                        && n == pedido
                        && chave_pc.is_none()
                        && pontos.contains(&de) =>
                    {
                        match situacao {
                            silli_ponto::OK if chave != [0; 32] => {
                                chave_pc = Some(chave);
                                candidatos = lista.into_iter().map(SocketAddr::V4).collect();
                                c.aviso(Fase::Procurando, "PC encontrado, abrindo a conexão…");
                            }
                            silli_ponto::OK => {
                                return Ok(
                                    "O ponto de encontro não confirmou a identidade do PC".into()
                                )
                            }
                            silli_ponto::NAO_ENCONTRADO => {
                                return Ok(format!(
                                    "{} não está ligado (ou o código está errado)",
                                    formata_codigo(p.codigo)
                                ))
                            }
                            _ => return Ok("Tentativas demais. Espere um minuto.".into()),
                        }
                    }
                    Some(Msg::Situacao {
                        pedido: n,
                        situacao: silli_ponto::PC_CALADO,
                    }) if lan.is_none()
                        && n == pedido
                        && rx.sessao.is_none()
                        && pontos.contains(&de) =>
                    {
                        pc_calado = true;
                        c.aviso(
                            Fase::Procurando,
                            "Achei o PC, mas ele ainda não respondeu. Esperando mais um pouco…",
                        );
                    }
                    Some(Msg::EncontradoLan {
                        codigo,
                        pedido: n,
                        chave,
                    }) if codigo == p.codigo
                        && n == pedido
                        && chave != [0; 32]
                        && de.port() == silli_ponto::PORTA_LAN
                        && p.redes.contem_par(de) =>
                    {
                        if let Some(b) = lan.as_mut().filter(|b| b.oferta.is_none()) {
                            chave_pc = Some(chave);
                            b.oferta = Some((de, agora));
                            b.repetiu = false;
                            b.envia(&rx, codigo, pedido);
                            c.aviso(Fase::Procurando, "PC encontrado na rede local…");
                        }
                    }
                    _ => {}
                },
                EventoRx::NovaSessao(de, _) => {
                    cache = None;
                    canal = CanalEnvio::default();
                    trava(&c.estado).caminho = de.to_string();
                    c.aviso(Fase::Autenticando, "Conferindo a identidade do PC…");
                }
                EventoRx::Quadro(q) => {
                    if !rx.cifrado() {
                        continue;
                    }
                    let Some((cab, dados)) = desembala(&q.dados) else {
                        continue;
                    };
                    if cab.largura == 0 || cab.altura == 0 {
                        continue;
                    }
                    quadros += 1;
                    trava(&c.fila).poe(Quadro {
                        cab,
                        dados: dados.to_vec(),
                    });
                    c.chegou.notify_one();
                }
                EventoRx::Perdidos(n) => perdidos = perdidos.saturating_add(n),
                EventoRx::Outro(b) => {
                    if rx.cifrado() {
                        if let Some((fluxo, seq, opus)) = som::le(&b) {
                            if c.ouvir.load(Ordering::Relaxed) {
                                trava(&c.som).poe(fluxo, seq, opus);
                            }
                            continue;
                        }
                        if let Some(s) = som::le_estado(&b) {
                            if c.ouvir.load(Ordering::Relaxed) {
                                trava(&c.estado).som = s;
                            }
                            continue;
                        }
                        let mut respostas = Vec::new();
                        if trava(&c.texto).chegou(&b, &mut respostas) {
                            for p in respostas {
                                rx.envia_ao_par(&p);
                            }
                            continue;
                        }
                        if let Some((id, texto)) = le_chat(&b) {
                            let mut ack = vec![MAGIA[0], MAGIA[1], VERSAO, CHAT_ACK];
                            ack.extend_from_slice(&id.to_le_bytes());
                            rx.envia_ao_par(&ack);
                            if !chats.contains(&id) {
                                chats.push_back(id);
                                if chats.len() > 128 {
                                    chats.pop_front();
                                }
                                c.recado(&format!("Mensagem do PC: {texto}"));
                            }
                            continue;
                        }
                        if let Some(m) = le_mensagem(&b) {
                            if let Some(n) = crate::qualidade::le_confirmacao(m) {
                                trava(&c.estado).qualidade = n;
                            } else if let Some(s) = controle::le_mensagem(m) {
                                let mut e = trava(&c.estado);
                                // Resposta atrasada depois de desligar aqui não religa nada.
                                if e.controle != CONTROLE_DESLIGADO {
                                    (e.controle, e.controle_erro) = match s {
                                        Situacao::Pronto => (CONTROLE_PRONTO, String::new()),
                                        Situacao::SemDriver => (CONTROLE_SEM_DRIVER, String::new()),
                                        Situacao::Erro(t) => (CONTROLE_ERRO, limpa(&t)),
                                        Situacao::Desligado => (CONTROLE_DESLIGADO, String::new()),
                                    };
                                }
                            } else if !m.starts_with("VIDEO:") && !m.starts_with("ENTRADA:") {
                                c.recado(m);
                            }
                            continue;
                        }
                        if let Some(s) = le_ack(&b) {
                            canal.confirma(s);
                            continue;
                        }
                    }
                    if let Some(d) = aperto::le_desafio(&b).filter(|_| !conectado) {
                        if let Some((_, pkt)) = cache.as_ref().filter(|(n, _)| *n == d.nonce) {
                            rx.envia_ao_par(pkt);
                            continue;
                        }
                        match aperto::responde(&d, chave_pc, p.codigo, &p.senha, &p.nome) {
                            Ok((pkt, cifra)) => {
                                rx.prepara_cifra(cifra);
                                rx.envia_ao_par(&pkt);
                                cache = Some((d.nonce, pkt));
                                // A assinatura, que cobre o nome, acabou de ser conferida.
                                trava(&c.estado).nome_pc = limpa(&d.nome());
                                c.aviso(
                                    Fase::Autenticando,
                                    if p.senha.trim().is_empty() {
                                        "Peça para a pessoa do outro PC aceitar…"
                                    } else {
                                        "Conferindo a senha…"
                                    },
                                );
                            }
                            // Na rede local qualquer um pode responder: tenta pelo ponto de encontro.
                            Err(_) if lan.is_some() => {}
                            Err(m) => return Ok(m.into()),
                        }
                    } else if let Some(r) = aperto::le_resposta(&b) {
                        match r {
                            // Só vale depois de conferirmos a identidade e respondermos ao desafio.
                            aperto::ACEITO => {
                                if cache.is_some() {
                                    rx.confirma_cifra();
                                }
                            }
                            aperto::AGUARDANDO => {
                                if !conectado {
                                    c.aviso(Fase::Autenticando, aperto::texto_resposta(r));
                                }
                            }
                            _ => {
                                if cache.is_some() {
                                    if r == aperto::SENHA_ERRADA {
                                        c.motivo(Motivo::SenhaErrada);
                                    }
                                    return Ok(aperto::texto_resposta(r).into());
                                }
                            }
                        }
                    }
                }
                EventoRx::FimSessao(_) => {
                    if conectado {
                        c.motivo(Motivo::Interrompida);
                    }
                    if conectado || cache.is_some() || lan.is_none() {
                        return Ok("A conexão com o PC caiu".into());
                    }
                }
            }
        }

        // O "aceito" pode se perder: o primeiro pacote cifrado que abrir também liga a cifra.
        if !conectado && rx.cifrado() {
            conectado = true;
            c.aviso(Fase::Conectado, "");
            if c.ouvir.load(Ordering::Relaxed) {
                canal.empurra(Ev::Controle {
                    cmd: CMD_AUDIO,
                    arg: som::flags(true),
                });
            }
        }
        if conectado {
            let mut saida = Vec::new();
            trava(&c.texto).tick(agora, &mut saida);
            for p in saida {
                rx.envia_ao_par(&p);
            }
        }
        if canal.saturou() {
            c.motivo(Motivo::Interrompida);
            return Ok("Sessão encerrada: o PC parou de confirmar o mouse e o teclado".into());
        }
        if rx.cifrado() {
            if let Some(pkt) = canal.pacote(passou(comeco).as_micros() as u64) {
                rx.envia_ao_par(&pkt);
            }
        }

        if agora >= prox_medida {
            prox_medida = agora + Duration::from_secs(1);
            if let Some(s) = rx.sessao.as_mut() {
                s.atrasos.sort_unstable();
                let mut e = trava(&c.estado);
                e.qps = quadros;
                e.mbps = s.bytes_janela as f64 * 8.0 / 1e6;
                e.atraso_ms = percentil(&s.atrasos, 0.5) as f64 / 1000.0;
                e.perdidos = perdidos;
                drop(e);
                s.atrasos.clear();
                s.filas.clear();
                s.bytes_janela = 0;
            }
            quadros = 0;
        }
    }
}

/// Avisa o PC por um instante: se um pacote se perder, a repetição do canal cobre.
fn despede(rx: &mut Receptor, canal: &mut CanalEnvio) -> io::Result<()> {
    if !rx.cifrado() {
        return Ok(());
    }
    canal.empurra(Ev::Controle {
        cmd: CMD_DESCONECTAR,
        arg: 0,
    });
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_millis(250) && rx.sessao.is_some() {
        if let Some(pkt) = canal.pacote(agora_us()) {
            rx.envia_ao_par(&pkt);
        }
        for ev in rx.passo_filtrado(Duration::from_millis(5), |_| false)? {
            if let EventoRx::Outro(b) = ev {
                if let Some(s) = le_ack(&b) {
                    canal.confirma(s);
                }
            }
        }
    }
    Ok(())
}

fn le_mensagem(p: &[u8]) -> Option<&str> {
    (p.len() >= 4 && p.len() <= 604 && p[..4] == [MAGIA[0], MAGIA[1], VERSAO, MENSAGEM])
        .then(|| std::str::from_utf8(&p[4..]).ok())
        .flatten()
}

fn le_chat(p: &[u8]) -> Option<(u32, &str)> {
    if tipo(p)? != CHAT || p.len() < 10 {
        return None;
    }
    let id = u32::from_le_bytes(p[4..8].try_into().ok()?);
    let n = u16::from_le_bytes(p[8..10].try_into().ok()?) as usize;
    if n == 0 || n > MAX_CHAT || p.len() != 10 + n {
        return None;
    }
    Some((id, std::str::from_utf8(&p[10..]).ok()?))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::entrada::{CMD_MONITOR, CMD_QUALIDADE};
    use crate::som;
    use crate::rtp::Codec;
    use crate::simulador::{Opcoes, Simulador};

    fn pedido(s: &Simulador, senha: &str) -> Pedido {
        Pedido {
            codigo: s.codigo,
            senha: senha.into(),
            nome: "Celular de teste".into(),
            pontos: vec![s.ponto.to_string()],
            redes: SubRedes::default(),
        }
    }

    fn espera_fim(m: &Motor) -> Estado {
        let t = Instant::now();
        while m.estado().fase != Fase::Fim {
            assert!(t.elapsed() < Duration::from_secs(20), "{:?}", m.estado());
            std::thread::sleep(Duration::from_millis(10));
        }
        m.estado()
    }

    /// A fila é fechada logo depois do estado final; nenhum quadro pode ter sido entregue.
    fn sem_video(m: &Motor) {
        assert!(m.quadro(Duration::from_secs(1)).is_err());
    }

    fn espera(o_que: &str, mut cond: impl FnMut() -> bool) {
        let t = Instant::now();
        while !cond() {
            assert!(t.elapsed() < Duration::from_secs(10), "não aconteceu: {o_que}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Celular pede o som; o PC (simulado, como o Windows) manda Opus de 10 ms pela sessão
    /// cifrada; sai tom de verdade. Desligando, o PC para de mandar.
    #[test]
    fn som_do_pc_toca_no_celular_e_para_quando_desliga() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        espera("conectar", || m.estado().fase == Fase::Conectado);
        assert_eq!(sim.pacotes_de_som(), 0, "sem pedir, o PC não manda som");
        m.ouvir(true);
        let mut buf = [0i16; som::AMOSTRAS];
        let mut energia = 0f64;
        let t = Instant::now();
        let mut tocados = 0;
        while t.elapsed() < Duration::from_millis(1500) {
            if m.som(&mut buf) {
                tocados += 1;
                energia += buf.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let (recebidos, _, preenchidos, _) = m.medidas_som();
        assert!(tocados > 80, "{tocados} pacotes tocados, {recebidos} recebidos");
        assert!(preenchidos < 5, "{preenchidos} buracos no localhost");
        assert!(energia / (tocados as f64 * som::AMOSTRAS as f64) > 1e6, "saiu silêncio");
        m.ouvir(false);
        std::thread::sleep(Duration::from_millis(400));
        let parou = sim.pacotes_de_som();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(sim.pacotes_de_som(), parou, "o PC parou de mandar");
        assert!(!m.som(&mut buf));
    }

    #[test]
    fn texto_copiado_vai_e_volta_quando_os_dois_permitem() {
        let sim = Simulador::sobe(Opcoes {
            texto: true,
            ..Opcoes::default()
        });
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        m.texto(true);
        espera("conectar", || m.estado().fase == Fase::Conectado);
        espera("o PC dizer que permite", || m.estado().texto.contains("sincronizado"));
        m.copiou("copiado no celular".into());
        espera("chegar no PC", || {
            sim.texto_do_celular().as_deref() == Some("copiado no celular")
        });
        let longo = "linha com acentuação\n".repeat(100);
        sim.copia_no_pc(&longo);
        let mut veio = None;
        espera("chegar no celular", || {
            veio = veio.take().or_else(|| m.texto_recebido());
            veio.is_some()
        });
        assert_eq!(veio.as_deref(), Some(longo.as_str()));
        assert_eq!(m.texto_recebido(), None, "entrega uma vez só");
    }

    #[test]
    fn texto_copiado_desligado_no_pc_explica_onde_ligar() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        m.texto(true);
        espera("conectar", || m.estado().fase == Fase::Conectado);
        std::thread::sleep(Duration::from_millis(1500));
        assert!(m.estado().texto.contains("Ligue também no PC"), "{}", m.estado().texto);
        m.copiou("não vai".into());
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(sim.texto_do_celular(), None);
    }

    #[test]
    fn senha_certa_mostra_video_e_entrega_toques_em_ordem() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        let q = m
            .quadro(Duration::from_secs(10))
            .unwrap()
            .expect("sem vídeo");
        assert!(q.cab.chave, "o primeiro quadro precisa ser quadro-chave");
        assert_eq!(
            (q.cab.largura, q.cab.altura, q.cab.codec),
            (1280, 720, Codec::H264)
        );
        let t = Instant::now();
        while m.estado().fase != Fase::Conectado {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(m.estado().nome_pc, "PC simulado");
        let evs = [
            Ev::Move { x: 640, y: 360 },
            Ev::Botao {
                botao: 0,
                desce: true,
            },
            Ev::Botao {
                botao: 0,
                desce: false,
            },
            Ev::Texto {
                utf16: 0xE7,
                desce: true,
            },
            Ev::Texto {
                utf16: 0xE7,
                desce: false,
            },
            Ev::Controle {
                cmd: CMD_MONITOR,
                arg: 1,
            },
        ];
        for ev in evs {
            m.entrada(ev);
        }
        assert_eq!(sim.espera_eventos(evs.len()), evs);
        m.encerra();
        assert_eq!(espera_fim(&m).aviso, "Sessão encerrada");
        assert_eq!(
            sim.espera_eventos(evs.len() + 1).last(),
            Some(&Ev::Controle {
                cmd: CMD_DESCONECTAR,
                arg: 0
            }),
            "o PC precisa saber que o celular saiu"
        );
        assert_eq!(
            sim.nome_de_quem_entrou().as_deref(),
            Some("Celular de teste")
        );
    }

    #[test]
    fn pc_confirma_a_qualidade_sem_virar_recado() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        assert!(m.quadro(Duration::from_secs(10)).unwrap().is_some());
        let t = Instant::now();
        while m.estado().fase != Fase::Conectado {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(m.estado().qualidade, None);
        for n in [3, 1] {
            m.entrada(Ev::Controle {
                cmd: CMD_QUALIDADE,
                arg: n,
            });
            let t = Instant::now();
            while m.estado().qualidade != Some(n as u8) {
                assert!(t.elapsed() < Duration::from_secs(5), "{:?}", m.estado());
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(m.estado().recado_n, 0, "{}", m.estado().recado);
    }

    fn conectado(m: &Motor) {
        assert!(m.quadro(Duration::from_secs(10)).unwrap().is_some());
        let t = Instant::now();
        while m.estado().fase != Fase::Conectado {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn manetes(evs: &[Ev]) -> Vec<Ev> {
        evs.iter()
            .copied()
            .filter(|e| matches!(e, Ev::Manete { .. }))
            .collect()
    }

    #[test]
    fn controle_so_passa_depois_que_o_pc_pluga() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        conectado(&m);
        // Antes de pedir: nada vai ao PC.
        m.manete(controle::botao::A, 0, [0; 4]);
        m.controle(true);
        assert_eq!(m.estado().controle, CONTROLE_ESPERANDO);
        let t = Instant::now();
        while m.estado().controle != CONTROLE_PRONTO {
            assert!(t.elapsed() < Duration::from_secs(5), "{:?}", m.estado());
            std::thread::sleep(Duration::from_millis(5));
        }
        let apertado = Ev::Manete {
            botoes: controle::botao::B | controle::botao::LB,
            gatilhos: 0xF0,
            eixos: [127, -127, 5, -5],
        };
        m.manete(controle::botao::B | controle::botao::LB, 0xF0, [127, -127, 5, -5]);
        m.controle(false);
        assert_eq!(m.estado().controle, CONTROLE_DESLIGADO);
        m.manete(controle::botao::Y, 0, [0; 4]);
        m.entrada(Ev::Roda { dy: 120, dx: 0 });
        let evs = sim.espera_eventos(4);
        assert_eq!(manetes(&evs), vec![apertado], "{evs:?}");
        assert!(evs.contains(&Ev::Roda { dy: 120, dx: 0 }));
        assert_eq!(m.estado().recado_n, 0, "{}", m.estado().recado);
    }

    #[test]
    fn pc_antigo_nunca_recebe_o_controle() {
        let sim = Simulador::sobe(Opcoes {
            pc_antigo: true,
            ..Opcoes::default()
        });
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        conectado(&m);
        m.controle(true);
        std::thread::sleep(Duration::from_millis(500));
        m.manete(controle::botao::A, 0, [0; 4]);
        m.entrada(Ev::Roda { dy: 120, dx: 0 });
        let evs = sim.espera_eventos(2);
        assert!(evs.contains(&Ev::Roda { dy: 120, dx: 0 }), "{evs:?}");
        assert!(manetes(&evs).is_empty(), "{evs:?}");
        assert_eq!(m.estado().controle, CONTROLE_ESPERANDO);
    }

    #[test]
    fn aceite_sem_senha_conecta() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "")).unwrap();
        assert!(m.quadro(Duration::from_secs(10)).unwrap().is_some());
    }

    #[test]
    fn senha_errada_nao_mostra_nada() {
        let sim = Simulador::sobe(Opcoes::default());
        let m = Motor::conecta(pedido(&sim, "zzzz-zzzz")).unwrap();
        let fim = espera_fim(&m);
        assert_eq!(fim.aviso, "senha incorreta");
        assert_eq!(fim.motivo, Motivo::SenhaErrada);
        sem_video(&m);
    }

    #[test]
    fn queda_encerramento_e_falha_tem_motivos_diferentes() {
        let abre = |sim: &Simulador| {
            let m = Motor::conecta(pedido(sim, "abcd-efgh")).unwrap();
            let t = Instant::now();
            while m.estado().fase != Fase::Conectado {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", m.estado());
                std::thread::sleep(Duration::from_millis(5));
            }
            m
        };
        let sim = Simulador::sobe(Opcoes::default());
        let m = abre(&sim);
        m.encerra();
        assert_eq!(espera_fim(&m).motivo, Motivo::Encerrada);

        let m = abre(&sim);
        drop(sim); // o PC some sem avisar
        assert_eq!(espera_fim(&m).motivo, Motivo::Interrompida);

        let sim = Simulador::sobe(Opcoes::default());
        let mut p = pedido(&sim, "abcd-efgh");
        p.codigo += 1;
        let m = Motor::conecta(p).unwrap();
        assert_eq!(espera_fim(&m).motivo, Motivo::Falhou);

        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        m.encerra();
        assert_eq!(espera_fim(&m).motivo, Motivo::Encerrada, "cancelar não é falha");
    }

    #[test]
    fn identidade_trocada_aborta_sem_mandar_a_prova_da_senha() {
        let sim = Simulador::sobe(Opcoes {
            chave_falsa: true,
            ..Opcoes::default()
        });
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        let e = espera_fim(&m);
        assert!(e.aviso.contains("identidade"), "{}", e.aviso);
        sem_video(&m);
        assert_eq!(sim.nome_de_quem_entrou(), None);
    }

    #[test]
    fn video_sem_cifra_e_aceito_falso_sao_ignorados() {
        let sim = Simulador::sobe(Opcoes {
            sem_cifra: true,
            ..Opcoes::default()
        });
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(2) {
            assert!(!matches!(m.quadro(Duration::from_millis(50)), Ok(Some(_))));
            assert_ne!(m.estado().fase, Fase::Conectado);
        }
        assert!(
            sim.quadros_enviados() > 10,
            "o teste precisa ter enviado vídeo aberto"
        );
    }

    #[test]
    fn codigo_desconhecido_explica_o_motivo() {
        let sim = Simulador::sobe(Opcoes::default());
        let mut p = pedido(&sim, "abcd-efgh");
        p.codigo += 1;
        let e = espera_fim(&Motor::conecta(p).unwrap());
        assert!(e.aviso.contains("não está ligado"), "{}", e.aviso);
    }

    /// Ponto de encontro de verdade, com o caminho reserva ligado ou não.
    fn ponto_real(reserva: bool) -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(ponto) = sock.local_addr().unwrap() else {
            unreachable!()
        };
        std::thread::spawn(move || silli_ponto::servidor::roda(sock, reserva.then_some(ponto)));
        SocketAddr::V4(ponto)
    }

    /// Conecta, confere vídeo e toque e devolve o caminho usado.
    fn usa(sim: &Simulador, toque: u16, ja_vistos: usize) -> String {
        let m = Motor::conecta(pedido(sim, "abcd-efgh")).unwrap();
        for _ in 0..30 {
            let q = m.quadro(Duration::from_secs(8)).unwrap();
            assert!(q.is_some(), "{:?}", m.estado());
        }
        while m.estado().fase != Fase::Conectado {
            std::thread::sleep(Duration::from_millis(5));
        }
        let ev = Ev::Move { x: toque, y: 1 };
        m.entrada(ev);
        assert_eq!(sim.espera_eventos(ja_vistos + 1).last(), Some(&ev));
        let caminho = m.estado().caminho;
        m.encerra();
        assert_eq!(espera_fim(&m).aviso, "Sessão encerrada");
        assert_eq!(sim.espera_eventos(ja_vistos + 2).len(), ja_vistos + 2);
        caminho
    }

    #[test]
    fn caminho_direto_bloqueado_usa_o_ponto_e_reconecta_em_seguida() {
        let ponto = ponto_real(true);
        let sim = Simulador::registrado(Opcoes::default(), ponto, true).unwrap();
        assert_eq!(usa(&sim, 100, 0), ponto.to_string());
        assert_eq!(usa(&sim, 200, 2), ponto.to_string());
    }

    #[test]
    fn caminho_direto_aberto_nao_passa_pelo_ponto() {
        let ponto = ponto_real(true);
        let sim = Simulador::registrado(Opcoes::default(), ponto, false).unwrap();
        assert_ne!(usa(&sim, 100, 0), ponto.to_string());
    }

    #[test]
    fn sem_caminho_reserva_a_conexao_bloqueada_falha() {
        let ponto = ponto_real(false);
        let sim = Simulador::registrado(Opcoes::default(), ponto, true).unwrap();
        let e = espera_fim(&Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap());
        assert!(e.aviso.contains("não abriu"), "{}", e.aviso);
    }

    /// O PC está registrado mas não atende: o ponto avisa e o celular diz pra conferir o PC, não a
    /// rede (o primeiro usuário de fora, 07/12/2026, viu "tente outra rede" e não era a rede).
    #[test]
    fn pc_que_nao_atende_e_explicado_pelo_ponto() {
        let ponto = ponto_real(true);
        let op = Opcoes {
            calado: true,
            ..Opcoes::default()
        };
        let sim = Simulador::registrado(op, ponto, true).unwrap();
        let m = Motor::conecta(pedido(&sim, "abcd-efgh")).unwrap();
        let t = Instant::now();
        let mut viu_espera = false;
        while m.estado().fase != Fase::Fim && t.elapsed() < Duration::from_secs(20) {
            viu_espera |= m.estado().aviso.contains("ainda não respondeu");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(viu_espera, "o aviso do ponto chega antes de desistir");
        assert_eq!(espera_fim(&m).aviso, falha_ao_abrir(false, true));
    }

    #[test]
    fn sem_resposta_do_pc_sem_aviso_do_ponto_fala_da_rede() {
        assert!(falha_ao_abrir(false, false).contains("Tente outra"));
        assert!(falha_ao_abrir(true, false).contains("internet do celular"));
        assert!(falha_ao_abrir(true, true).contains("internet do celular"), "sem ponto, nada de PC");
    }

    #[test]
    fn senha_errada_pelo_caminho_reserva_nao_mostra_nada() {
        let sim = Simulador::registrado(Opcoes::default(), ponto_real(true), true).unwrap();
        let m = Motor::conecta(pedido(&sim, "zzzz-zzzz")).unwrap();
        assert_eq!(espera_fim(&m).aviso, "senha incorreta");
        sem_video(&m);
    }

    #[test]
    fn chat_mal_formado_e_recusado() {
        let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, CHAT, 5, 0, 0, 0, 2, 0];
        assert_eq!(le_chat(&p), None, "faltam os 2 bytes do texto");
        p.extend_from_slice(b"oi");
        assert_eq!(le_chat(&p), Some((5, "oi")));
        p.push(b'!');
        assert_eq!(le_chat(&p), None, "sobra byte");
    }

    #[test]
    fn fila_cheia_recomeca_no_quadro_chave() {
        let q = |chave| Quadro {
            cab: CabQuadro {
                codec: Codec::H264,
                chave,
                largura: 2,
                altura: 2,
                monitor: 0,
                monitores: 1,
            },
            dados: vec![],
        };
        let mut f = Fila::default();
        f.poe(q(false));
        assert!(
            f.quadros.is_empty(),
            "sem quadro-chave não dá para decodificar"
        );
        f.poe(q(true));
        for _ in 0..MAX_FILA {
            f.poe(q(false));
        }
        assert!(f.quadros.is_empty() && !f.tem_chave);
        f.poe(q(false));
        assert!(f.quadros.is_empty());
        f.poe(q(true));
        assert_eq!(f.quadros.len(), 1);
    }
}
