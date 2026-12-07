//! PC simulado: ponto de encontro + anfitrião no mesmo processo, com a autenticação e a cifra reais.
//! Serve aos testes e ao emulador Android. Nunca entra no APK.

use crate::aperto::{self, Identidade};
use crate::entrada::{le_entrada, pacote_ack, CanalRecebe, Ev, CMD_DESCONECTAR, CMD_MONITOR, CMD_QUALIDADE};
use crate::quadro::{embala, CabQuadro};
use crate::rtp::Codec;
use silli_ponto::{Msg, NAO_ENCONTRADO, OK};
use silli_transporte::emissor::{ConfigEmissor, Emissor};
use silli_transporte::relogio::agora_us;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// (é quadro-chave, bytes Annex B)
pub type Video = Vec<(bool, Vec<u8>)>;

#[derive(Clone)]
pub struct Opcoes {
    pub codigo: u32,
    pub senha: String,
    pub porta_ponto: u16,
    /// Endereço que o ponto de encontro informa ao celular (10.0.2.2 no emulador).
    pub anuncia: Ipv4Addr,
    pub largura: u16,
    pub altura: u16,
    pub video: Video,
    /// O ponto informa outra identidade (alguém no meio do caminho).
    pub chave_falsa: bool,
    /// Diz "aceito" e manda vídeo aberto, sem aperto de mão.
    pub sem_cifra: bool,
    /// Build 18 ou anterior: ignora a troca de qualidade.
    pub pc_antigo: bool,
    /// Registra no ponto mas não atende a chamada (sem internet de volta, silli travado).
    pub calado: bool,
    /// O PC permite o texto copiado (Configurações → Texto copiado).
    pub texto: bool,
    pub mostra: bool,
}

impl Default for Opcoes {
    fn default() -> Self {
        Self {
            codigo: 123_456_789,
            senha: "abcd-efgh".into(),
            porta_ponto: 0,
            anuncia: Ipv4Addr::LOCALHOST,
            largura: 1280,
            altura: 720,
            video: (0..30)
                .map(|i| (i % 10 == 0, vec![i as u8; 3000]))
                .collect(),
            chave_falsa: false,
            sem_cifra: false,
            pc_antigo: false,
            calado: false,
            texto: false,
            mostra: false,
        }
    }
}

#[derive(Default)]
struct Visto {
    eventos: Mutex<Vec<Ev>>,
    nome: Mutex<Option<String>>,
    quadros: AtomicU32,
    fila: AtomicU32,
    parar: AtomicBool,
    /// Pacotes de som mandados (tom de 440 Hz quando o celular pede).
    som: AtomicU32,
    /// Texto copiado: o que chegou do celular e o que o PC "copiou" para mandar.
    texto_recebido: Mutex<Option<String>>,
    texto_a_mandar: Mutex<Option<String>>,
}

pub struct Simulador {
    pub codigo: u32,
    pub ponto: SocketAddr,
    visto: Arc<Visto>,
}

impl Simulador {
    pub fn sobe(op: Opcoes) -> Self {
        let sock = UdpSocket::bind(("127.0.0.1", op.porta_ponto)).expect("porta do ponto simulado");
        sock.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let ponto = sock.local_addr().unwrap();
        let visto: Arc<Visto> = Arc::default();
        let (codigo_pc, v) = (op.codigo, visto.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 1500];
            while !v.parar.load(Ordering::Relaxed) {
                let Ok((n, de)) = sock.recv_from(&mut buf) else {
                    continue;
                };
                let Some(Msg::Procura { codigo, pedido, .. }) = Msg::le(&buf[..n]) else {
                    continue;
                };
                if codigo != op.codigo {
                    let r = Msg::Encontrado {
                        pedido,
                        situacao: NAO_ENCONTRADO,
                        chave: [0; 32],
                        candidatos: vec![],
                    };
                    let _ = sock.send_to(&r.bytes(), de);
                    continue;
                }
                let sessao = UdpSocket::bind("127.0.0.1:0").unwrap();
                let porta = sessao.local_addr().unwrap().port();
                let semente = if op.chave_falsa { [8; 32] } else { [7; 32] };
                let r = Msg::Encontrado {
                    pedido,
                    situacao: OK,
                    chave: Identidade::de_semente(semente).publica(),
                    candidatos: vec![SocketAddrV4::new(op.anuncia, porta)],
                };
                let _ = sock.send_to(&r.bytes(), de);
                let (op, v) = (op.clone(), v.clone());
                std::thread::spawn(move || match atende(sessao, &[de], &op, &v) {
                    Ok(()) if op.mostra => println!("sessão terminou"),
                    Err(e) if op.mostra => println!("sessão terminou com erro: {e}"),
                    _ => {}
                });
            }
        });
        Self {
            codigo: codigo_pc,
            ponto,
            visto,
        }
    }

    /// PC simulado que se registra num ponto de encontro de verdade, como o app do Windows.
    /// `so_reserva`: como se o caminho direto estivesse bloqueado, só fala com o próprio ponto.
    pub fn registrado(op: Opcoes, ponto: SocketAddr, so_reserva: bool) -> std::io::Result<Self> {
        let sock = UdpSocket::bind("0.0.0.0:0")?;
        let visto: Arc<Visto> = Arc::default();
        let (codigo, v) = (op.codigo, visto.clone());
        let registra = Msg::Registra {
            codigo,
            dono: [9; 16],
            chave: Identidade::de_semente([7; 32]).publica(),
            locais: vec![],
        }
        .bytes();
        sock.set_read_timeout(Some(Duration::from_secs(3)))?;
        sock.send_to(&registra, ponto)?;
        let mut buf = [0u8; 1500];
        let (n, de) = sock.recv_from(&mut buf)?;
        if de != ponto
            || !matches!(
                Msg::le(&buf[..n]),
                Some(Msg::Registrado { situacao: OK, .. })
            )
        {
            return Err(std::io::Error::other("o ponto não aceitou o registro"));
        }
        // Continua registrando durante a sessão, pelo mesmo socket dela.
        let (batida, v2) = (sock.try_clone()?, visto.clone());
        std::thread::spawn(move || {
            while !v2.parar.load(Ordering::Relaxed) {
                let _ = batida.send_to(&registra, ponto);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        std::thread::spawn(move || {
            let mut atendidos = Vec::new();
            while !v.parar.load(Ordering::Relaxed) {
                let _ = sock.set_nonblocking(false);
                let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
                let Ok((n, de)) = sock.recv_from(&mut buf) else {
                    continue;
                };
                let Some(Msg::Chamada {
                    pedido, candidatos, ..
                }) = Msg::le(&buf[..n])
                else {
                    continue;
                };
                if de != ponto || atendidos.contains(&pedido) || op.calado {
                    continue;
                }
                atendidos.push(pedido);
                let lista: Vec<SocketAddr> = candidatos
                    .into_iter()
                    .map(SocketAddr::V4)
                    .filter(|c| !so_reserva || *c == ponto)
                    .collect();
                let fim = sock.try_clone().and_then(|s| atende(s, &lista, &op, &v));
                if op.mostra {
                    println!("sessão terminou: {fim:?}");
                }
            }
        });
        Ok(Self {
            codigo,
            ponto,
            visto,
        })
    }

    pub fn espera_eventos(&self, n: usize) -> Vec<Ev> {
        let t = Instant::now();
        loop {
            let v = self.visto.eventos.lock().unwrap().clone();
            if v.len() >= n || t.elapsed() > Duration::from_secs(5) {
                return v;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn nome_de_quem_entrou(&self) -> Option<String> {
        self.visto.nome.lock().unwrap().clone()
    }

    /// Bytes que o PC simulado ainda não conseguiu mandar.
    pub fn fila_de_envio(&self) -> u32 {
        self.visto.fila.load(Ordering::Relaxed)
    }

    pub fn pacotes_de_som(&self) -> u32 {
        self.visto.som.load(Ordering::Relaxed)
    }

    /// Texto copiado que chegou do celular.
    pub fn texto_do_celular(&self) -> Option<String> {
        self.visto.texto_recebido.lock().unwrap().clone()
    }

    /// Simula alguém copiando um texto no PC.
    pub fn copia_no_pc(&self, texto: &str) {
        *self.visto.texto_a_mandar.lock().unwrap() = Some(texto.into());
    }

    pub fn quadros_enviados(&self) -> u32 {
        self.visto.quadros.load(Ordering::Relaxed)
    }
}

impl Drop for Simulador {
    fn drop(&mut self) {
        self.visto.parar.store(true, Ordering::Relaxed);
    }
}

fn atende(
    sock: UdpSocket,
    candidatos: &[SocketAddr],
    op: &Opcoes,
    v: &Visto,
) -> std::io::Result<()> {
    let cfg = ConfigEmissor {
        inicial_bps: 30e6,
        min_bps: 24e6,
        max_bps: 50e6,
        pular_acima_ms: None,
        ..Default::default()
    };
    let mut em = Emissor::conecta_algum(sock, candidatos, cfg, Duration::from_secs(6))?;
    let espera = Duration::from_millis(2);
    if op.sem_cifra {
        em.envia_cru(&aperto::pacote_resposta(aperto::ACEITO));
    } else {
        let d = aperto::desafio(&Identidade::de_semente([7; 32]), op.codigo, "PC simulado");
        let (inicio, mut ultimo) = (Instant::now(), None::<Instant>);
        let pedido = loop {
            if inicio.elapsed() > Duration::from_secs(8) || v.parar.load(Ordering::Relaxed) {
                return Ok(());
            }
            if ultimo.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                em.envia_cru(&d.pacote);
                ultimo = Some(Instant::now());
            }
            em.bombeia()?;
            let achou =
                std::iter::from_fn(|| em.outros.pop_front()).find_map(|b| aperto::le_pedido(&b));
            if let Some(p) = achou {
                break p;
            }
            std::thread::sleep(espera);
        };
        *v.nome.lock().unwrap() = Some(pedido.nome.clone());
        let com_senha = pedido.modo == aperto::MODO_SENHA;
        if com_senha && !d.confere_senha(&pedido, &op.senha) {
            for _ in 0..3 {
                em.envia_cru(&aperto::pacote_resposta(aperto::SENHA_ERRADA));
            }
            if op.mostra {
                println!("senha errada de {}", pedido.nome);
            }
            return Ok(());
        }
        let cifra = d.cifra(&pedido, com_senha.then_some(op.senha.as_str()));
        for _ in 0..3 {
            em.envia_cru(&aperto::pacote_resposta(aperto::ACEITO));
        }
        em.ativa_cifra(cifra);
        if op.mostra {
            println!("entrou: {}", pedido.nome);
        }
    }

    let mut canal = CanalRecebe::default();
    let (mut i, mut monitor) = (0usize, 0u8);
    let mut prox = Instant::now();
    let mut texto = crate::texto::Texto::novo(op.texto, 7_000);
    let (mut tom, mut som_seq, mut prox_som) = (None::<Vec<Vec<u8>>>, 0u32, Instant::now());
    while !v.parar.load(Ordering::Relaxed) {
        em.bombeia()?;
        if agora_us().saturating_sub(em.ultimo_contato_us) > 5_000_000 {
            return Ok(());
        }
        while let Some(b) = em.outros.pop_front() {
            let mut respostas = Vec::new();
            if texto.chegou(&b, &mut respostas) {
                for p in respostas {
                    em.envia_cru(&p);
                }
                if let Some(t) = texto.recebido.take() {
                    *v.texto_recebido.lock().unwrap() = Some(t);
                }
                continue;
            }
            let Some((seq, evs)) = le_entrada(&b) else {
                continue;
            };
            let (novos, ack) = canal.recebe(seq, &evs);
            em.envia_cru(&pacote_ack(ack));
            for ev in novos {
                if op.mostra {
                    println!("{ev:?}");
                }
                v.eventos.lock().unwrap().push(ev);
                match ev {
                    Ev::Controle {
                        cmd: CMD_MONITOR,
                        arg,
                    } => monitor = (arg as u8).min(1),
                    Ev::Controle {
                        cmd: CMD_QUALIDADE,
                        arg,
                    } if !op.pc_antigo => {
                        // Mesma mensagem (tipo 13) do `servico.rs` do Windows.
                        let mut msg = vec![b'S', b'I', 1, 13];
                        msg.extend_from_slice(crate::qualidade::confirmacao(arg).as_bytes());
                        em.envia_cru(&msg);
                    }
                    Ev::Controle {
                        cmd: crate::entrada::CMD_AUDIO,
                        arg,
                    } => {
                        tom = (arg & 1 != 0).then(tom_440);
                        prox_som = Instant::now();
                    }
                    Ev::Controle {
                        cmd: crate::entrada::CMD_CONTROLE,
                        arg,
                    } if !op.pc_antigo => {
                        use crate::controle::{mensagem, Situacao};
                        let s = if arg != 0 { Situacao::Pronto } else { Situacao::Desligado };
                        let mut msg = vec![b'S', b'I', 1, 13];
                        msg.extend_from_slice(mensagem(&s).as_bytes());
                        em.envia_cru(&msg);
                    }
                    Ev::Controle {
                        cmd: CMD_DESCONECTAR,
                        ..
                    } => return Ok(()),
                    _ => {}
                }
            }
        }
        if let Some(t) = v.texto_a_mandar.lock().unwrap().take() {
            texto.copiou(t);
        }
        let mut saida = Vec::new();
        texto.tick(Instant::now(), &mut saida);
        for p in saida {
            em.envia_cru(&p);
        }
        // Som como o Windows: um pacote Opus a cada 10 ms.
        if let Some(t) = tom.as_ref() {
            while Instant::now() >= prox_som {
                prox_som += Duration::from_millis(10);
                let p = crate::som::pacote(42, som_seq, &t[som_seq as usize % t.len()]);
                som_seq = som_seq.wrapping_add(1);
                em.envia_cru(&p);
                v.som.fetch_add(1, Ordering::Relaxed);
            }
        }
        if Instant::now() >= prox && !op.video.is_empty() {
            prox += Duration::from_millis(33);
            let (chave, dados) = &op.video[i % op.video.len()];
            i += 1;
            let cab = CabQuadro {
                codec: Codec::H264,
                chave: *chave,
                largura: op.largura,
                altura: op.altura,
                monitor,
                monitores: 2,
            };
            em.envia_quadro(&embala(cab, dados), agora_us());
            v.quadros.fetch_add(1, Ordering::Relaxed);
        }
        v.fila.store(em.fila_bytes() as u32, Ordering::Relaxed);
        // Mesma regra do app do Windows: dormir com pacote para sair atrasa o vídeo.
        if em.folga_us() > 1500 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    Ok(())
}

/// 1 s de tom de 440 Hz em pacotes Opus de 10 ms (estéreo, 48 kHz), como o Windows manda.
fn tom_440() -> Vec<Vec<u8>> {
    use crate::som::{AMOSTRAS, TAXA};
    let mut enc =
        opus2::Encoder::new(TAXA, opus2::Channels::Stereo, opus2::Application::LowDelay).unwrap();
    (0..100)
        .map(|k| {
            let pcm: Vec<i16> = (0..AMOSTRAS)
                .map(|i| {
                    let t = (k * AMOSTRAS / 2 + i / 2) as f32 / TAXA as f32;
                    ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16
                })
                .collect();
            let mut out = vec![0u8; 1200];
            let n = enc.encode(&pcm, &mut out).unwrap();
            out.truncate(n);
            out
        })
        .collect()
}
