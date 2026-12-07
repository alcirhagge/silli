//! Caminho reserva: quando os dois lados não se alcançam (NAT de operadora, VPN…), o ponto de
//! encontro repassa os pacotes do transporte entre eles, pela mesma porta em que os dois já falam.
//!
//! - Ele se oferece como mais um candidato: nenhum app precisa saber que isto existe.
//! - Só começa a repassar depois de `ESPERA_DIRETA`; até lá, o caminho direto tem a vez.
//! - Só repassa entre os endereços que o próprio ponto viu no REGISTRA e no PROCURA. Antes de quem
//!   vê responder, passa só o OLA, que tem 8 bytes.
//! - Não tem chave nenhuma: vídeo, mouse e teclado passam cifrados de ponta a ponta.

use std::net::SocketAddrV4;
use std::time::{Duration, Instant};

/// As conexões diretas medidas abriram em até 1 s.
pub const ESPERA_DIRETA: Duration = Duration::from_secs(2);
/// O PC tenta por 6 s e quem vê desiste em 12 s.
const VALIDADE_PEDIDO: Duration = Duration::from_secs(12);
/// O PC manda OLA a todos os candidatos (o ponto é um deles) assim que recebe a CHAMADA, e repete.
/// Nada em 4 s: o PC não está respondendo (sem internet agora, ocupado ou o silli travado).
pub const ESPERA_RESPOSTA_PC: Duration = Duration::from_secs(4);
/// Numa sessão viva, os dois lados mandam algo pelo menos a cada 1 s.
const SILENCIO: Duration = Duration::from_secs(10);
/// Se quem vê parar de responder, o vídeo para logo de gastar a banda do servidor.
const SILENCIO_DE_QUEM_VE: Duration = Duration::from_secs(4);
const MAX_PEDIDOS: usize = 32;
const MAX_SESSOES: usize = 4;
/// Por sessão, somando os dois sentidos: 80 Mbps (o vídeo usa 20, mais o reparo).
const MAX_BYTES_POR_SEGUNDO: usize = 10_000_000;
const MAX_PACOTE: usize = 1400;

// Mesmos números de `silli_transporte::pacote` (a imagem do servidor leva só esta pasta).
const CABECALHO: [u8; 3] = [b'S', b'I', 1];
const OLA: u8 = 3;
const OLA_RESP: u8 = 4;

struct Pedido {
    pc: SocketAddrV4,
    quem_ve: SocketAddrV4,
    numero: u32,
    criado: Instant,
    /// Sessão do último OLA repassado: a resposta precisa ser dela.
    ola: Option<u32>,
    /// OLAs que o PC mandou por aqui (pra saber, se não abrir, de que lado parou).
    olas_do_pc: u32,
    /// Quem vê já foi avisado de que o PC não respondeu.
    avisado: bool,
}

struct Sessao {
    pc: SocketAddrV4,
    quem_ve: SocketAddrV4,
    id: u32,
    inicio: Instant,
    visto_pc: Instant,
    visto_quem_ve: Instant,
    janela: Instant,
    bytes_janela: usize,
    bytes: u64,
}

#[derive(Default)]
pub struct Retransmissor {
    pedidos: Vec<Pedido>,
    sessoes: Vec<Sessao>,
    /// Linhas para o registro do servidor. Quem usa esvazia.
    pub avisos: Vec<String>,
}

impl Retransmissor {
    /// Alguém procurou um PC. true = pode oferecer o ponto de encontro como candidato.
    pub fn oferece(
        &mut self,
        pc: SocketAddrV4,
        quem_ve: SocketAddrV4,
        numero: u32,
        agora: Instant,
    ) -> bool {
        self.limpa(agora);
        if pc == quem_ve {
            return false;
        }
        if let Some(i) = self.pedidos.iter().position(|p| p.pc == pc) {
            let p = &self.pedidos[i];
            if p.quem_ve == quem_ve && p.numero == numero {
                return true; // repetição: a espera continua contando do primeiro
            }
            // O PC atende um por vez: outra pessoa não toma o lugar de quem já está chamando.
            if p.quem_ve.ip() != quem_ve.ip() {
                return false;
            }
            let velho = self.pedidos.remove(i);
            self.anota_pedido(&velho, "substituído por outro pedido");
        }
        // Cada endereço procura um PC por vez; o pedido novo substitui o anterior.
        let (trocados, ficam): (Vec<Pedido>, Vec<Pedido>) = std::mem::take(&mut self.pedidos)
            .into_iter()
            .partition(|p| p.quem_ve == quem_ve);
        self.pedidos = ficam;
        for p in &trocados {
            self.anota_pedido(p, "substituído por outro pedido");
        }
        if self.pedidos.len() >= MAX_PEDIDOS {
            return false;
        }
        self.pedidos.push(Pedido {
            pc,
            quem_ve,
            numero,
            criado: agora,
            ola: None,
            olas_do_pc: 0,
            avisado: false,
        });
        true
    }

    /// Pedidos em que o PC não mandou nenhum OLA em `ESPERA_RESPOSTA_PC`: (quem vê, pedido),
    /// uma vez cada. Quem vê troca o "tente outra rede" por "confira o PC".
    pub fn calados(&mut self, agora: Instant) -> Vec<(SocketAddrV4, u32)> {
        let mut saida = Vec::new();
        for p in &mut self.pedidos {
            let idade = passou(p.criado, agora);
            if !p.avisado
                && p.olas_do_pc == 0
                && idade >= ESPERA_RESPOSTA_PC
                && idade < VALIDADE_PEDIDO
            {
                p.avisado = true;
                saida.push((p.quem_ve, p.numero));
            }
        }
        for (quem_ve, numero) in &saida {
            self.avisos.push(format!(
                "pedido {numero} de {quem_ve}: o PC não respondeu à chamada em {} s; avisando quem vê",
                ESPERA_RESPOSTA_PC.as_secs()
            ));
        }
        saida
    }

    /// Chegou um pacote do transporte. Some(destino) = repassar sem mudar nada.
    pub fn pacote(&mut self, de: SocketAddrV4, b: &[u8], agora: Instant) -> Option<SocketAddrV4> {
        if b.len() < 4 || b.len() > MAX_PACOTE || b[..3] != CABECALHO {
            return None;
        }
        if let Some((tipo, id)) = le_ola(b) {
            if let Some(resultado) = self.abertura(de, tipo, id, agora) {
                return resultado;
            }
        }
        let s = self
            .sessoes
            .iter_mut()
            .find(|s| s.pc == de || s.quem_ve == de)?;
        let do_pc = s.pc == de;
        let visto = if do_pc { s.visto_pc } else { s.visto_quem_ve };
        if passou(visto, agora) >= SILENCIO
            || (do_pc && passou(s.visto_quem_ve, agora) >= SILENCIO_DE_QUEM_VE)
        {
            return None;
        }
        if do_pc {
            s.visto_pc = agora;
        } else {
            s.visto_quem_ve = agora;
        }
        if passou(s.janela, agora) >= Duration::from_secs(1) {
            s.janela = agora;
            s.bytes_janela = 0;
        }
        if s.bytes_janela + b.len() > MAX_BYTES_POR_SEGUNDO {
            return None;
        }
        s.bytes_janela += b.len();
        s.bytes += b.len() as u64;
        Some(if do_pc { s.quem_ve } else { s.pc })
    }

    /// OLA e OLA_RESP em aberto só existem enquanto a conexão é aberta. None = não é daqui.
    fn abertura(
        &mut self,
        de: SocketAddrV4,
        tipo: u8,
        id: u32,
        agora: Instant,
    ) -> Option<Option<SocketAddrV4>> {
        // Sessão que já abriu: repetição do OLA ou da resposta segue o caminho normal.
        if self
            .sessoes
            .iter()
            .any(|s| s.id == id && (s.pc == de || s.quem_ve == de))
        {
            return None;
        }
        let i = self.pedidos.iter().position(|p| {
            passou(p.criado, agora) < VALIDADE_PEDIDO
                && if tipo == OLA {
                    p.pc == de
                } else {
                    p.quem_ve == de && p.ola == Some(id)
                }
        })?;
        if tipo == OLA {
            // O PC só abre outra sessão depois que a anterior acabou, então ela não conta no limite.
            let outras = self.sessoes.iter().filter(|s| s.pc != de).count();
            let p = &mut self.pedidos[i];
            p.olas_do_pc = p.olas_do_pc.saturating_add(1);
            if passou(p.criado, agora) < ESPERA_DIRETA || outras >= MAX_SESSOES {
                return Some(None);
            }
            if p.ola.is_none() {
                let aviso = format!(
                    "{} respondeu pelo caminho reserva: OLA repassado a {}",
                    p.pc, p.quem_ve
                );
                self.avisos.push(aviso);
            }
            let p = &mut self.pedidos[i];
            p.ola = Some(id);
            return Some(Some(p.quem_ve));
        }
        let outras = self.sessoes.iter().filter(|s| s.pc != self.pedidos[i].pc);
        if outras.count() >= MAX_SESSOES {
            return Some(None);
        }
        let p = self.pedidos.remove(i);
        let (terminadas, vivas) = std::mem::take(&mut self.sessoes)
            .into_iter()
            .partition(|s| s.pc == p.pc || s.quem_ve == p.quem_ve);
        self.sessoes = vivas;
        self.anota_fim(terminadas);
        self.avisos.push(format!(
            "caminho direto não abriu: repassando {} ↔ {}",
            p.pc, p.quem_ve
        ));
        self.sessoes.push(Sessao {
            pc: p.pc,
            quem_ve: p.quem_ve,
            id,
            inicio: agora,
            visto_pc: agora,
            visto_quem_ve: agora,
            janela: agora,
            bytes_janela: 0,
            bytes: 0,
        });
        Some(Some(p.pc))
    }

    /// Esquece pedidos vencidos e sessões em que um dos lados sumiu.
    pub fn limpa(&mut self, agora: Instant) {
        let (vencidos, ficam): (Vec<Pedido>, Vec<Pedido>) = std::mem::take(&mut self.pedidos)
            .into_iter()
            .partition(|p| passou(p.criado, agora) >= VALIDADE_PEDIDO);
        self.pedidos = ficam;
        for p in &vencidos {
            self.anota_pedido(p, "venceu");
        }
        let (terminadas, vivas) =
            std::mem::take(&mut self.sessoes)
                .into_iter()
                .partition(|s: &Sessao| {
                    passou(s.visto_pc, agora) >= SILENCIO
                        || passou(s.visto_quem_ve, agora) >= SILENCIO
                });
        self.sessoes = vivas;
        self.anota_fim(terminadas);
    }

    /// Pedido que sai sem ter virado repasse. Não é falha por si: a conexão direta pode ter
    /// aberto. Mas, se quem vê disse que não conectou, isto diz de que lado parou.
    fn anota_pedido(&mut self, p: &Pedido, como: &str) {
        let situacao = match (p.olas_do_pc, p.ola) {
            (0, _) => "o PC não mandou nenhum OLA por aqui".to_string(),
            (n, None) => format!("o PC mandou {n} OLA(s), todos antes da vez do reserva"),
            (n, Some(_)) => format!("o PC mandou {n} OLA(s) e quem vê não respondeu ao repassado"),
        };
        self.avisos.push(format!(
            "pedido {} → {} {como} sem repasse: {situacao}",
            p.quem_ve, p.pc
        ));
    }

    fn anota_fim(&mut self, terminadas: Vec<Sessao>) {
        for s in terminadas {
            self.avisos.push(format!(
                "fim do repasse {} ↔ {}: {:.1} MB em {} s",
                s.pc,
                s.quem_ve,
                s.bytes as f64 / 1e6,
                passou(s.inicio, s.visto_pc.max(s.visto_quem_ve)).as_secs()
            ));
        }
    }
}

fn passou(desde: Instant, agora: Instant) -> Duration {
    agora.saturating_duration_since(desde)
}

fn le_ola(b: &[u8]) -> Option<(u8, u32)> {
    (b.len() == 8 && (b[3] == OLA || b[3] == OLA_RESP))
        .then(|| (b[3], u32::from_le_bytes([b[4], b[5], b[6], b[7]])))
}

#[cfg(test)]
mod testes {
    use super::*;

    const DADOS: [u8; 20] = {
        let mut b = [7u8; 20];
        b[0] = b'S';
        b[1] = b'I';
        b[2] = 1;
        b[3] = 10;
        b
    };

    fn a(s: &str) -> SocketAddrV4 {
        s.parse().unwrap()
    }
    fn pc() -> SocketAddrV4 {
        a("1.1.1.1:47801")
    }
    fn cel() -> SocketAddrV4 {
        a("2.2.2.2:46496")
    }
    fn s(n: f64) -> Duration {
        Duration::from_secs_f64(n)
    }
    fn ola(tipo: u8, id: u32) -> Vec<u8> {
        let mut b = vec![b'S', b'I', 1, tipo];
        b.extend_from_slice(&id.to_le_bytes());
        b
    }
    /// Sessão 9 aberta 2 s depois de `t`.
    fn aberta(t: Instant) -> Retransmissor {
        let mut r = Retransmissor::default();
        assert!(r.oferece(pc(), cel(), 1, t));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(2.0)), Some(cel()));
        assert_eq!(r.pacote(cel(), &ola(OLA_RESP, 9), t + s(2.0)), Some(pc()));
        r
    }

    #[test]
    fn caminho_direto_tem_dois_segundos_de_vantagem() {
        let t = Instant::now();
        let mut r = Retransmissor::default();
        assert!(r.oferece(pc(), cel(), 1, t));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(1.9)), None);
        // PROCURA repetido não recomeça a espera.
        assert!(r.oferece(pc(), cel(), 1, t + s(1.9)));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(2.0)), Some(cel()));
    }

    #[test]
    fn repassa_nos_dois_sentidos_depois_da_resposta() {
        let t = Instant::now();
        let mut r = aberta(t);
        let t = t + s(2.1);
        assert_eq!(r.pacote(pc(), &DADOS, t), Some(cel()));
        assert_eq!(r.pacote(cel(), &DADOS, t), Some(pc()));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t), Some(cel()));
        assert_eq!(r.pacote(cel(), &ola(OLA_RESP, 9), t), Some(pc()));
    }

    #[test]
    fn antes_da_resposta_so_passa_o_ola() {
        let t = Instant::now();
        let mut r = Retransmissor::default();
        r.oferece(pc(), cel(), 1, t);
        let t = t + s(3.0);
        assert_eq!(r.pacote(pc(), &DADOS, t), None);
        assert_eq!(r.pacote(cel(), &DADOS, t), None);
        assert_eq!(r.pacote(cel(), &ola(OLA_RESP, 9), t), None, "sem OLA antes");
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t), Some(cel()));
        assert_eq!(r.pacote(cel(), &ola(OLA_RESP, 8), t), None, "outra sessão");
        let estranho = a("2.2.2.2:46497");
        assert_eq!(r.pacote(estranho, &ola(OLA_RESP, 9), t), None);
        assert!(r.sessoes.is_empty(), "só quem procurou abre a sessão");
        assert_eq!(r.pacote(cel(), &ola(OLA, 9), t), None, "sentido trocado");
        assert_eq!(r.pacote(pc(), &DADOS, t), None);
    }

    #[test]
    fn estranho_e_pacote_de_outro_protocolo_nao_passam() {
        let t = Instant::now();
        let mut r = aberta(t);
        let t = t + s(2.1);
        for de in ["9.9.9.9:1", "1.1.1.1:47802", "2.2.2.2:46497"] {
            assert_eq!(r.pacote(a(de), &DADOS, t), None);
            assert_eq!(r.pacote(a(de), &ola(OLA, 9), t), None);
            assert_eq!(r.pacote(a(de), &ola(OLA_RESP, 9), t), None);
        }
        assert_eq!(r.pacote(pc(), b"SILLI-NAT1", t), None);
        assert_eq!(r.pacote(pc(), b"SI", t), None);
        let mut grande = DADOS.to_vec();
        grande.resize(MAX_PACOTE + 1, 0);
        assert_eq!(r.pacote(pc(), &grande, t), None);
        assert!(!r.oferece(pc(), pc(), 5, t));
    }

    #[test]
    fn procurar_de_novo_nao_derruba_a_sessao_aberta() {
        let t = Instant::now();
        let mut r = aberta(t);
        let outro = a("3.3.3.3:5000");
        assert!(r.oferece(pc(), outro, 2, t + s(3.0)));
        let t = t + s(5.5);
        assert_eq!(r.pacote(outro, &ola(OLA_RESP, 9), t), None);
        assert_eq!(r.pacote(outro, &DADOS, t), None);
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t), Some(cel()));
        assert_eq!(r.pacote(pc(), &DADOS, t), Some(cel()));
    }

    #[test]
    fn reconectar_logo_depois_de_sair_funciona() {
        let t = Instant::now();
        let mut r = aberta(t);
        // Socket novo no celular = porta nova, com a sessão antiga ainda lembrada.
        let novo = a("2.2.2.2:46498");
        assert!(r.oferece(pc(), novo, 2, t + s(3.0)));
        let t = t + s(5.0);
        assert_eq!(r.pacote(pc(), &ola(OLA, 10), t), Some(novo));
        assert_eq!(r.pacote(novo, &ola(OLA_RESP, 10), t), Some(pc()));
        assert_eq!(r.pacote(pc(), &DADOS, t), Some(novo));
        assert_eq!(r.pacote(cel(), &DADOS, t), None, "a antiga acabou");
        assert_eq!(r.sessoes.len(), 1);
    }

    #[test]
    fn outra_pessoa_nao_toma_o_pedido_de_quem_esta_chamando() {
        let t = Instant::now();
        let mut r = Retransmissor::default();
        assert!(r.oferece(pc(), cel(), 1, t));
        assert!(!r.oferece(pc(), a("3.3.3.3:5000"), 2, t + s(1.0)));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(2.0)), Some(cel()));
        // Vencido o pedido, a vez fica livre.
        assert!(r.oferece(pc(), a("3.3.3.3:5000"), 3, t + s(12.0)));
    }

    #[test]
    fn para_quando_um_lado_some() {
        let t = Instant::now();
        let mut r = aberta(t);
        // Só o PC fala: para de repassar 4 s depois do último sinal de quem vê.
        for i in 1..8 {
            let passou = i as f64 * 0.5;
            assert_eq!(r.pacote(pc(), &DADOS, t + s(2.0 + passou)), Some(cel()));
        }
        assert_eq!(r.pacote(pc(), &DADOS, t + s(6.0)), None);
        // Uma oscilação curta da rede se recupera.
        assert_eq!(r.pacote(cel(), &DADOS, t + s(7.0)), Some(pc()));
        assert_eq!(r.pacote(pc(), &DADOS, t + s(7.0)), Some(cel()));
        r.limpa(t + s(16.9));
        assert_eq!(r.sessoes.len(), 1);
        r.limpa(t + s(17.0));
        assert!(r.sessoes.is_empty());
        assert!(r.avisos.last().unwrap().starts_with("fim do repasse"));
        assert_eq!(r.pacote(cel(), &DADOS, t + s(17.0)), None);
    }

    #[test]
    fn limita_banda_pedidos_e_sessoes() {
        let t = Instant::now();
        let mut r = aberta(t);
        let cheio = {
            let mut b = DADOS.to_vec();
            b.resize(1000, 0);
            b
        };
        let t1 = t + s(3.0);
        let passaram = (0..20_000)
            .filter(|_| r.pacote(pc(), &cheio, t1).is_some())
            .count();
        assert_eq!(passaram, MAX_BYTES_POR_SEGUNDO / 1000);
        assert_eq!(r.pacote(pc(), &cheio, t + s(4.0)), Some(cel()));

        let end = |rede: u8, i: usize| a(&format!("{rede}.0.0.{i}:1000"));
        let mut r = Retransmissor::default();
        for i in 0..MAX_PEDIDOS {
            assert!(r.oferece(end(10, i), end(20, i), 1, t));
        }
        assert!(!r.oferece(end(10, 99), end(20, 99), 1, t));
        for i in 0..=MAX_SESSOES {
            let passa = r.pacote(end(10, i), &ola(OLA, 50), t + s(2.0));
            assert_eq!(passa.is_some(), i < MAX_SESSOES, "sessão {i}");
            r.pacote(end(20, i), &ola(OLA_RESP, 50), t + s(2.0));
        }
        assert_eq!(r.sessoes.len(), MAX_SESSOES);
    }

    #[test]
    fn limite_de_sessoes_vale_tambem_para_respostas_simultaneas() {
        let t = Instant::now();
        let end = |rede: u8, i: usize| a(&format!("{rede}.0.0.{i}:1000"));
        let mut r = Retransmissor::default();
        for i in 0..=MAX_SESSOES {
            assert!(r.oferece(end(10, i), end(20, i), 1, t));
            assert!(r.pacote(end(10, i), &ola(OLA, 50), t + s(2.0)).is_some());
        }
        for i in 0..=MAX_SESSOES {
            r.pacote(end(20, i), &ola(OLA_RESP, 50), t + s(2.0));
        }
        assert_eq!(r.sessoes.len(), MAX_SESSOES);
    }

    #[test]
    fn pc_que_nao_responde_e_avisado_a_quem_ve_uma_vez() {
        let t = Instant::now();
        let mut r = Retransmissor::default();
        assert!(r.oferece(pc(), cel(), 7, t));
        assert!(r.calados(t + s(3.9)).is_empty(), "ainda dentro do prazo do PC");
        assert_eq!(r.calados(t + s(4.0)), vec![(cel(), 7)]);
        assert!(r.calados(t + s(5.0)).is_empty(), "avisa uma vez só");
        assert!(r.avisos.last().unwrap().contains("o PC não respondeu à chamada"));
        // PC que respondeu (mesmo antes da vez do reserva) não gera aviso.
        assert!(r.oferece(pc(), cel(), 8, t + s(20.0)));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(20.3)), None);
        assert!(r.calados(t + s(25.0)).is_empty());
        // Pedido vencido também não (quem vê já desistiu).
        assert!(r.oferece(pc(), cel(), 9, t + s(40.0)));
        assert!(r.calados(t + s(52.0)).is_empty());
    }

    #[test]
    fn pedido_que_nao_abre_diz_de_que_lado_parou() {
        let t = Instant::now();
        let mut r = Retransmissor::default();
        // 1) O PC nem chegou a falar com o servidor.
        assert!(r.oferece(pc(), cel(), 1, t));
        r.limpa(t + s(12.0));
        assert!(r.avisos.last().unwrap().ends_with("o PC não mandou nenhum OLA por aqui"));
        // 2) O PC falou, o OLA foi repassado, quem vê não respondeu.
        assert!(r.oferece(pc(), cel(), 2, t + s(20.0)));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(20.5)), None);
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(22.0)), Some(cel()));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(22.3)), Some(cel()));
        let repassado = r.avisos.iter().filter(|a| a.contains("OLA repassado")).count();
        assert_eq!(repassado, 1, "avisa uma vez só por pedido");
        r.limpa(t + s(32.0));
        assert!(r
            .avisos
            .last()
            .unwrap()
            .ends_with("o PC mandou 3 OLA(s) e quem vê não respondeu ao repassado"));
        // 3) Só OLAs antes da vez do reserva (a conexão direta abriu), trocado por outro pedido.
        assert!(r.oferece(pc(), cel(), 3, t + s(40.0)));
        assert_eq!(r.pacote(pc(), &ola(OLA, 9), t + s(40.5)), None);
        assert!(r.oferece(pc(), cel(), 4, t + s(41.0)));
        assert!(r
            .avisos
            .last()
            .unwrap()
            .ends_with("substituído por outro pedido sem repasse: o PC mandou 1 OLA(s), todos antes da vez do reserva"));
        // Repasse que abre não deixa aviso de pedido.
        let antes = r.avisos.len();
        assert_eq!(r.pacote(pc(), &ola(OLA, 5), t + s(43.0)), Some(cel()));
        assert_eq!(r.pacote(cel(), &ola(OLA_RESP, 5), t + s(43.0)), Some(pc()));
        r.limpa(t + s(50.0));
        assert!(r.avisos[antes..].iter().all(|a| !a.starts_with("pedido")));
    }
}
