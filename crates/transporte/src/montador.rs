//! Lado de quem recebe: junta os pedaços, usa o reparo quando falta algum e entrega os quadros EM ORDEM.
//! Quadro que não fica pronto até o prazo é dado como perdido e o fluxo segue
//! (em vídeo ao vivo, esperar um quadro velho é pior que pular).
//!
//! Reenvio (NACK): quando faltam mais pedaços do que o reparo cobre (perda em rajada), o montador
//! pede ao emissor só o que falta — `pedidos()` diz o quê e quando. Ele pede quando:
//!   - já chegou pedaço do quadro SEGUINTE (o emissor manda em ordem, então o anterior acabou), ou
//!   - o quadro ficou parado sem pedaço novo por `CAUDA_US` (perdeu-se o fim e não veio outro quadro);
//!   - um quadro inteiro sumiu (número pulado) → pede o quadro todo.
//! Sem resposta, pede de novo depois de ~2 idas e voltas, até `MAX_PEDIDOS` vezes.
//! A ida e volta é medida pelos próprios reenvios (pedaço marcado com `reenvio`); enquanto nenhum
//! reenvio chegou (PC acessado antigo, que ignora o pedido), o prazo de desistir não muda.

use crate::fec;
use crate::pacote::{CabDado, Pedido, PEDACO};
use std::collections::BTreeMap;

/// Folga pra pedaço que só chegou trocado de ordem, antes de dar como perdido.
const GRACA_US: u64 = 3_000;
/// Quadro sem pedaço novo por esse tempo, e nenhum outro chegando: o fim dele se perdeu.
const CAUDA_US: u64 = 25_000;
const MAX_PEDIDOS: u8 = 4;
/// Enquanto a ida e volta não foi medida, quanto esperar pra pedir de novo.
const REESPERA_INICIAL_US: u64 = 40_000;
/// Teto do prazo esticado pela ida e volta (segurar mais que isso trava a imagem).
const PRAZO_MAX_US: u64 = 250_000;

const MAX_QUADRO_BYTES: usize = 16 * 1024 * 1024;
const MAX_QUADROS_PENDENTES: usize = 32;
const MAX_DISTANCIA_QUADRO: u32 = 64;
const MAX_MEMORIA_PENDENTE: usize = 64 * 1024 * 1024;

pub struct Quadro {
    pub numero: u32,
    pub dados: Vec<u8>,
    /// true se precisou do reparo (FEC) pra fechar.
    pub recuperado: bool,
    /// Carimbo de quando o emissor criou o quadro (relógio do emissor).
    pub ts_quadro: u64,
    /// Quando o último pedaço necessário chegou (relógio local).
    pub completo_us: u64,
}

pub enum Evento {
    Entregue(Quadro),
    /// Quadros pulados (número do primeiro, quantos).
    Perdidos(u32, u32),
}

struct Parcial {
    k: usize,
    m: usize,
    tam: usize,
    ts_quadro: u64,
    originais: Vec<Option<Vec<u8>>>,
    reparo: Vec<(usize, Vec<u8>)>,
    presentes: usize,
    pronto: Option<(bool, u64)>,
    memoria: usize,
    primeiro_us: u64,
    ultimo_us: u64,
    pedidos: u8,
    ultimo_pedido_us: u64,
}

/// Pedido de um quadro que não apareceu nem com um pedaço.
#[derive(Clone, Copy)]
struct Sumido {
    pedidos: u8,
    ultimo_pedido_us: u64,
}

pub struct Montador {
    pend: BTreeMap<u32, Parcial>,
    proximo: Option<u32>,
    esperando_desde: Option<u64>,
    /// Quadros dados como perdidos recentemente (pra distinguir "tardio" de "sobra de reparo").
    desistidos: std::collections::VecDeque<u32>,
    pub prazo_us: u64,
    /// Pedaços de um quadro que já tinha sido dado como perdido: chegaram tarde demais.
    pub tardios: u64,
    /// Pedaços de um quadro já entregue (reparo que não precisou ser usado). Normal.
    pub sobras: u64,
    memoria_pendente: usize,
    /// Pede reenvio do que falta (padrão). Desligar só pra comparar.
    pub pede_reenvio: bool,
    sumidos: BTreeMap<u32, Sumido>,
    /// Ida e volta medida pelos reenvios (µs, suavizada). 0 = ainda não chegou nenhum reenvio.
    pub rtt_us: u64,
    /// Pedaços pedidos de novo, pedaços reenviados que chegaram e quadros que só fecharam com eles.
    pub pedacos_pedidos: u64,
    pub reenvios_recebidos: u64,
    pub salvos_por_reenvio: u64,
}

impl Montador {
    pub fn new(prazo_us: u64) -> Self {
        // Toda sessão numera os quadros a partir do 0: esperar por ele desde o início evita
        // entregar o 1 primeiro quando os dois chegam trocados logo na abertura.
        Self {
            pend: BTreeMap::new(),
            proximo: Some(0),
            esperando_desde: None,
            desistidos: Default::default(),
            prazo_us,
            tardios: 0,
            sobras: 0,
            memoria_pendente: 0,
            pede_reenvio: true,
            sumidos: BTreeMap::new(),
            rtt_us: 0,
            pedacos_pedidos: 0,
            reenvios_recebidos: 0,
            salvos_por_reenvio: 0,
        }
    }

    /// Prazo pra desistir de um quadro: o configurado, esticado pra caber um reenvio
    /// quando já se sabe que o outro lado reenvia (rtt medido).
    pub fn prazo_efetivo(&self) -> u64 {
        if self.pede_reenvio && self.rtt_us > 0 {
            self.prazo_us
                .max((self.rtt_us * 2 + 20_000).min(PRAZO_MAX_US))
        } else {
            self.prazo_us
        }
    }

    fn reespera(&self) -> u64 {
        if self.rtt_us > 0 {
            (self.rtt_us * 2).max(5_000)
        } else {
            REESPERA_INICIAL_US
        }
    }

    fn amostra_rtt(&mut self, pedido_us: u64, agora: u64) {
        if pedido_us == 0 {
            return;
        }
        let a = agora.saturating_sub(pedido_us).max(1);
        self.rtt_us = if self.rtt_us == 0 {
            a
        } else {
            (self.rtt_us * 7 + a) / 8
        };
    }

    /// O que pedir de novo agora. Chamar com frequência (o receptor chama a cada pacote).
    pub fn pedidos(&mut self, agora: u64) -> Vec<Pedido> {
        let mut saida = Vec::new();
        if !self.pede_reenvio {
            return saida;
        }
        let Some(prox) = self.proximo else {
            return saida;
        };
        let reespera = self.reespera();
        // Quadros que estão chegando, com a hora do primeiro pedaço de cada um.
        let chegadas: Vec<(u32, u64)> =
            self.pend.iter().map(|(n, p)| (*n, p.primeiro_us)).collect();
        // Primeiro pedaço de algum quadro mais novo que `n` (o emissor já passou de `n`).
        let seguinte = |n: u32| {
            chegadas
                .iter()
                .filter(|(m, _)| *m > n)
                .map(|(_, t)| *t)
                .min()
        };

        // Quadros sumidos: números sem nenhum pedaço, entre o próximo e o mais novo que chegou.
        self.sumidos.retain(|n, _| *n >= prox);
        if let Some(&(mais_novo, _)) = chegadas.last() {
            for n in prox..mais_novo {
                if self.pend.contains_key(&n) {
                    continue;
                }
                let depois = seguinte(n).unwrap_or(agora);
                let s = self.sumidos.entry(n).or_insert(Sumido {
                    pedidos: 0,
                    ultimo_pedido_us: 0,
                });
                let hora = if s.pedidos == 0 {
                    agora >= depois + GRACA_US
                } else {
                    s.pedidos < MAX_PEDIDOS && agora >= s.ultimo_pedido_us + reespera
                };
                if hora {
                    s.pedidos += 1;
                    s.ultimo_pedido_us = agora;
                    saida.push(Pedido {
                        quadro: n,
                        indices: Vec::new(),
                    });
                }
            }
        }

        for (&n, p) in self.pend.iter_mut() {
            if p.pronto.is_some() || p.pedidos >= MAX_PEDIDOS {
                continue;
            }
            let faltam = p.k.saturating_sub(p.presentes + p.reparo.len());
            if faltam == 0 {
                continue;
            }
            let hora = if p.pedidos == 0 {
                let passou = seguinte(n).is_some_and(|t| agora >= t + GRACA_US);
                passou || agora >= p.ultimo_us + CAUDA_US
            } else {
                agora >= p.ultimo_pedido_us + reespera
            };
            if !hora {
                continue;
            }
            // Basta qualquer `faltam` pedaços: os originais que faltam poupam a decodificação do reparo.
            let indices: Vec<u16> = p
                .originais
                .iter()
                .enumerate()
                .filter(|(_, o)| o.is_none())
                .map(|(i, _)| i as u16)
                .take(faltam)
                .collect();
            p.pedidos += 1;
            p.ultimo_pedido_us = agora;
            self.pedacos_pedidos += indices.len() as u64;
            saida.push(Pedido { quadro: n, indices });
        }
        for p in &saida {
            if p.indices.is_empty() {
                self.pedacos_pedidos += 1;
            }
        }
        saida
    }

    pub fn recebe(&mut self, c: &CabDado, pedaco: &[u8], agora: u64) {
        if matches!(self.proximo, Some(p) if c.quadro < p) {
            if self.desistidos.contains(&c.quadro) {
                self.tardios += 1;
            } else {
                self.sobras += 1;
            }
            return;
        }
        if pedaco.len() != PEDACO || c.tam_quadro == 0 || c.tam_quadro as usize > MAX_QUADRO_BYTES {
            return;
        }
        let (k, m) = (c.k as usize, c.m as usize);
        let tamanho = c.tam_quadro as usize;
        let esperado_k = tamanho.div_ceil(PEDACO).max(1);
        let max_m = k.div_ceil(2).max(1);
        if k == 0
            || k != esperado_k
            || m == 0
            || m > max_m
            || k + m > 32_768
            || c.indice as usize >= k + m
            || self
                .proximo
                .is_some_and(|p| c.quadro.saturating_sub(p) > MAX_DISTANCIA_QUADRO)
        {
            return;
        }
        let nova = !self.pend.contains_key(&c.quadro);
        if c.reenvio > 0 {
            self.reenvios_recebidos += 1;
            let pedido_us = if nova {
                self.sumidos
                    .get(&c.quadro)
                    .map_or(0, |s| s.ultimo_pedido_us)
            } else {
                self.pend.get(&c.quadro).map_or(0, |p| p.ultimo_pedido_us)
            };
            self.amostra_rtt(pedido_us, agora);
        }
        let base = k.saturating_mul(std::mem::size_of::<Option<Vec<u8>>>());
        if nova
            && (self.pend.len() >= MAX_QUADROS_PENDENTES
                || self
                    .memoria_pendente
                    .saturating_add(base)
                    .saturating_add(PEDACO)
                    > MAX_MEMORIA_PENDENTE)
        {
            return;
        }
        let e = self.pend.entry(c.quadro).or_insert_with(|| Parcial {
            k,
            m,
            tam: tamanho,
            ts_quadro: c.ts_quadro,
            originais: vec![None; k],
            reparo: Vec::new(),
            presentes: 0,
            pronto: None,
            memoria: base,
            primeiro_us: agora,
            ultimo_us: agora,
            pedidos: 0,
            ultimo_pedido_us: 0,
        });
        if e.pronto.is_some() || e.k != k || e.m != m {
            return;
        }
        e.ultimo_us = agora;
        if nova {
            // Era um quadro sumido que voltou pelo reenvio: segue a contagem de pedidos dele.
            if let Some(s) = self.sumidos.remove(&c.quadro) {
                e.pedidos = s.pedidos;
                e.ultimo_pedido_us = s.ultimo_pedido_us;
            }
        }
        let i = c.indice as usize;
        let mut adicionada = 0;
        if i < k {
            if e.originais[i].is_none() {
                if self.memoria_pendente.saturating_add(PEDACO) > MAX_MEMORIA_PENDENTE {
                    return;
                }
                e.originais[i] = Some(pedaco.to_vec());
                e.presentes += 1;
                adicionada = PEDACO;
            }
        } else if i < k + m {
            let r = i - k;
            if !e.reparo.iter().any(|(j, _)| *j == r) {
                if self.memoria_pendente.saturating_add(PEDACO) > MAX_MEMORIA_PENDENTE {
                    return;
                }
                e.reparo.push((r, pedaco.to_vec()));
                adicionada = PEDACO;
            }
        } else {
            return;
        }
        e.memoria = e.memoria.saturating_add(adicionada);
        self.memoria_pendente = self
            .memoria_pendente
            .saturating_add(adicionada)
            .saturating_add(if nova { base } else { 0 });
        if e.presentes == k {
            if e.pedidos > 0 {
                self.salvos_por_reenvio += 1;
            }
            e.pronto = Some((false, agora));
            let reparo_memoria = e.reparo.len().saturating_mul(PEDACO);
            e.reparo.clear();
            e.memoria = e.memoria.saturating_sub(reparo_memoria);
            self.memoria_pendente = self.memoria_pendente.saturating_sub(reparo_memoria);
        } else if e.presentes + e.reparo.len() >= k {
            let faltam = k.saturating_sub(e.presentes).saturating_mul(PEDACO);
            if self.memoria_pendente.saturating_add(faltam) <= MAX_MEMORIA_PENDENTE
                && fec::recupera(&mut e.originais, m, &e.reparo)
            {
                if e.pedidos > 0 {
                    self.salvos_por_reenvio += 1;
                }
                e.presentes = k;
                e.pronto = Some((true, agora));
                let reparo_memoria = e.reparo.len().saturating_mul(PEDACO);
                e.reparo.clear();
                e.memoria = e
                    .memoria
                    .saturating_add(faltam)
                    .saturating_sub(reparo_memoria);
                self.memoria_pendente = self
                    .memoria_pendente
                    .saturating_add(faltam)
                    .saturating_sub(reparo_memoria);
            }
        }
    }

    pub fn colhe(&mut self, agora: u64) -> Vec<Evento> {
        let mut ev = Vec::new();
        loop {
            let Some(&primeiro) = self.pend.keys().next() else {
                break;
            };
            let prox = *self.proximo.get_or_insert(primeiro);

            if self.pend.get(&prox).is_some_and(|p| p.pronto.is_some()) {
                let p = self.pend.remove(&prox).unwrap();
                self.memoria_pendente = self.memoria_pendente.saturating_sub(p.memoria);
                let (recuperado, completo_us) = p.pronto.unwrap();
                let mut dados = Vec::with_capacity(p.k * PEDACO);
                for o in p.originais.into_iter().flatten() {
                    dados.extend_from_slice(&o);
                }
                dados.truncate(p.tam);
                ev.push(Evento::Entregue(Quadro {
                    numero: prox,
                    dados,
                    recuperado,
                    ts_quadro: p.ts_quadro,
                    completo_us,
                }));
                self.proximo = Some(prox.wrapping_add(1));
                self.esperando_desde = None;
                continue;
            }

            // `prox` não está pronto. Só desiste dele se já tem quadro mais novo chegando.
            let Some(&mais_novo) = self
                .pend
                .range(prox.wrapping_add(1)..)
                .next()
                .map(|(n, _)| n)
            else {
                break;
            };
            let desde = *self.esperando_desde.get_or_insert(agora);
            if agora.saturating_sub(desde) < self.prazo_efetivo() {
                break;
            }
            // Pula o prox e todos os que nem apareceram até o mais novo que existe.
            let ate = if self.pend.contains_key(&prox) {
                prox.wrapping_add(1)
            } else {
                mais_novo
            };
            let ate = ate.max(prox.wrapping_add(1));
            for n in prox..ate {
                if let Some(p) = self.pend.remove(&n) {
                    self.memoria_pendente = self.memoria_pendente.saturating_sub(p.memoria);
                }
                self.desistidos.push_back(n);
                if self.desistidos.len() > 128 {
                    self.desistidos.pop_front();
                }
            }
            ev.push(Evento::Perdidos(prox, ate - prox));
            self.proximo = Some(ate);
            self.esperando_desde = None;
        }
        ev
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::fec::fatia;
    use crate::pacote::{Pedido, CAB_DADO};

    fn pacotes(numero: u32, tam: usize, fec: f64) -> Vec<(CabDado, Vec<u8>)> {
        let q: Vec<u8> = (0..tam).map(|i| (i as u32 ^ numero) as u8).collect();
        let (o, r) = fatia(&q, fec);
        let (k, m) = (o.len() as u16, r.len() as u16);
        o.into_iter()
            .chain(r)
            .enumerate()
            .map(|(i, p)| {
                let c = CabDado {
                    quadro: numero,
                    indice: i as u16,
                    k,
                    m,
                    tam_quadro: tam as u32,
                    ts_quadro: numero as u64 * 16_000,
                    ..Default::default()
                };
                let mut b = vec![0u8; CAB_DADO];
                c.escreve(&mut b);
                (CabDado::le(&b).unwrap(), p)
            })
            .collect()
    }

    fn entregues(ev: &[Evento]) -> Vec<(u32, bool)> {
        ev.iter()
            .filter_map(|e| match e {
                Evento::Entregue(q) => Some((q.numero, q.recuperado)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn entrega_em_ordem_mesmo_chegando_trocado() {
        let mut mt = Montador::new(50_000);
        let q0 = pacotes(0, 5000, 0.1);
        let q1 = pacotes(1, 5000, 0.1);
        for (c, p) in &q1 {
            mt.recebe(c, p, 10);
        }
        assert!(
            entregues(&mt.colhe(10)).is_empty(),
            "não pode entregar o 1 antes do 0"
        );
        for (c, p) in &q0 {
            mt.recebe(c, p, 20);
        }
        assert_eq!(entregues(&mt.colhe(20)), vec![(0, false), (1, false)]);
    }

    #[test]
    fn recupera_pelo_reparo_e_dados_batem() {
        let mut mt = Montador::new(50_000);
        let tam = 30_000;
        let original: Vec<u8> = (0..tam).map(|i| i as u8).collect();
        let ps = pacotes(0, tam, 0.2);
        for (i, (c, p)) in ps.iter().enumerate() {
            if i == 2 || i == 9 {
                continue; // perde dois originais
            }
            mt.recebe(c, p, 100);
        }
        let ev = mt.colhe(100);
        match &ev[..] {
            [Evento::Entregue(q)] => {
                assert!(q.recuperado);
                assert_eq!(q.dados, original);
            }
            _ => panic!("esperava 1 quadro recuperado"),
        }
    }

    #[test]
    fn desiste_do_quadro_velho_depois_do_prazo() {
        let mut mt = Montador::new(50_000);
        let q0 = pacotes(0, 20_000, 0.05);
        let q1 = pacotes(1, 5000, 0.1);
        // do quadro 0 chega só o primeiro pedaço
        mt.recebe(&q0[0].0, &q0[0].1, 0);
        for (c, p) in &q1 {
            mt.recebe(c, p, 1000);
        }
        assert!(mt.colhe(1000).is_empty());
        let ev = mt.colhe(60_000);
        assert!(matches!(ev[0], Evento::Perdidos(0, 1)));
        assert_eq!(entregues(&ev), vec![(1, false)]);
        // pedaço atrasado do 0 é descartado
        mt.recebe(&q0[1].0, &q0[1].1, 61_000);
        assert_eq!(mt.tardios, 1);
    }

    #[test]
    fn rejeita_cabecalhos_invalidos_antes_de_alocar() {
        let mut mt = Montador::new(50_000);
        let p = vec![0; PEDACO];
        let malformados = [
            CabDado {
                quadro: 0,
                indice: u16::MAX,
                k: u16::MAX,
                m: u16::MAX,
                tam_quadro: 1,
                ..Default::default()
            },
            CabDado {
                quadro: 0,
                indice: 0,
                k: 2,
                m: 1,
                tam_quadro: 1,
                ..Default::default()
            },
            CabDado {
                quadro: 65,
                indice: 0,
                k: 1,
                m: 1,
                tam_quadro: 1,
                ..Default::default()
            },
            CabDado {
                quadro: 0,
                indice: 0,
                k: 1,
                m: 1,
                tam_quadro: (MAX_QUADRO_BYTES + 1) as u32,
                ..Default::default()
            },
        ];
        for c in &malformados {
            mt.recebe(c, &p, 0);
        }
        assert!(mt.pend.is_empty());
        assert_eq!(mt.memoria_pendente, 0);
    }

    fn reenviado(mut c: CabDado) -> CabDado {
        c.reenvio = 1;
        c
    }

    #[test]
    fn rajada_alem_do_fec_pede_so_o_que_falta_e_fecha_com_o_reenvio() {
        let mut mt = Montador::new(60_000);
        let q0 = pacotes(0, 30_000, 0.05); // 27 originais + 2 de reparo
        let q1 = pacotes(1, 5000, 0.1);
        let perdidos = [4, 5, 6, 7]; // rajada de 4: o reparo cobre 2
        for (i, (c, p)) in q0.iter().enumerate() {
            if !perdidos.contains(&i) {
                mt.recebe(c, p, 100);
            }
        }
        assert!(mt.pedidos(500).is_empty(), "ainda pode chegar trocado");
        for (c, p) in &q1 {
            mt.recebe(c, p, 1_000);
        }
        assert!(mt.pedidos(3_999).is_empty(), "dentro da folga de ordem");
        let ped = mt.pedidos(4_000);
        assert_eq!(
            ped,
            vec![Pedido {
                quadro: 0,
                indices: vec![4, 5]
            }]
        );
        assert!(mt.pedidos(4_100).is_empty(), "não repete na hora");
        for i in [4, 5] {
            mt.recebe(&reenviado(q0[i].0), &q0[i].1, 6_000);
        }
        let ev = mt.colhe(6_000);
        assert_eq!(entregues(&ev), vec![(0, true), (1, false)]);
        assert_eq!(mt.rtt_us, 2_000);
        assert_eq!(
            (
                mt.salvos_por_reenvio,
                mt.reenvios_recebidos,
                mt.pedacos_pedidos
            ),
            (1, 2, 2)
        );
    }

    #[test]
    fn perda_que_o_fec_cobre_nao_pede_nada() {
        let mut mt = Montador::new(60_000);
        let q0 = pacotes(0, 30_000, 0.05);
        let q1 = pacotes(1, 5000, 0.1);
        for (i, (c, p)) in q0.iter().enumerate() {
            if i != 3 && i != 20 {
                mt.recebe(c, p, 100);
            }
        }
        for (c, p) in &q1 {
            mt.recebe(c, p, 1_000);
        }
        assert!(mt.pedidos(100_000).is_empty());
        assert_eq!(entregues(&mt.colhe(100_000)), vec![(0, true), (1, false)]);
    }

    #[test]
    fn fim_do_quadro_perdido_sem_quadro_novo_pede_pela_cauda() {
        let mut mt = Montador::new(60_000);
        let q0 = pacotes(0, 30_000, 0.05);
        let n = q0.len();
        for (c, p) in &q0[..n - 5] {
            mt.recebe(c, p, 1_000);
        }
        assert!(mt.pedidos(25_999).is_empty());
        let ped = mt.pedidos(26_000);
        assert_eq!(ped.len(), 1);
        assert_eq!(ped[0].indices, vec![24, 25, 26]); // 3 originais faltando; o reparo inteiro também
    }

    #[test]
    fn quadro_inteiro_sumido_e_pedido_inteiro() {
        let mut mt = Montador::new(60_000);
        let (q0, q1, q2) = (
            pacotes(0, 5000, 0.1),
            pacotes(1, 5000, 0.1),
            pacotes(2, 5000, 0.1),
        );
        for (c, p) in q0.iter().chain(&q2) {
            mt.recebe(c, p, 1_000);
        }
        assert_eq!(entregues(&mt.colhe(1_000)), vec![(0, false)]);
        assert!(mt.pedidos(3_999).is_empty());
        assert_eq!(
            mt.pedidos(4_000),
            vec![Pedido {
                quadro: 1,
                indices: vec![]
            }]
        );
        for (c, p) in &q1 {
            mt.recebe(&reenviado(*c), p, 9_000);
        }
        assert_eq!(entregues(&mt.colhe(9_000)), vec![(1, false), (2, false)]);
        assert_eq!(mt.rtt_us, 5_000);
        assert_eq!(mt.salvos_por_reenvio, 1);
    }

    #[test]
    fn sem_resposta_pede_de_novo_e_para_no_limite() {
        let mut mt = Montador::new(10_000_000);
        let q0 = pacotes(0, 30_000, 0.05);
        for (c, p) in &q0[..10] {
            mt.recebe(c, p, 0);
        }
        let mut vezes = Vec::new();
        for t in (25_000..400_000).step_by(1_000) {
            if !mt.pedidos(t).is_empty() {
                vezes.push(t);
            }
        }
        assert_eq!(vezes, vec![25_000, 65_000, 105_000, 145_000]);
    }

    #[test]
    fn prazo_so_estica_depois_que_o_outro_lado_reenvia() {
        let mut curto = Montador::new(10_000);
        assert_eq!(
            curto.prazo_efetivo(),
            10_000,
            "sem reenvio medido, o prazo é o configurado"
        );
        curto.rtt_us = 1;
        assert_eq!(curto.prazo_efetivo(), 20_002);
        let mut mt = Montador::new(60_000);
        assert_eq!(mt.prazo_efetivo(), 60_000);
        mt.rtt_us = 80_000;
        assert_eq!(mt.prazo_efetivo(), 180_000);
        mt.rtt_us = 1_000_000;
        assert_eq!(mt.prazo_efetivo(), PRAZO_MAX_US);
        mt.rtt_us = 1_000;
        assert_eq!(mt.prazo_efetivo(), 60_000);
        mt.pede_reenvio = false;
        mt.rtt_us = 80_000;
        assert_eq!(mt.prazo_efetivo(), 60_000);
    }

    #[test]
    fn desligado_nao_pede() {
        let mut mt = Montador::new(60_000);
        mt.pede_reenvio = false;
        let q0 = pacotes(0, 30_000, 0.05);
        for (c, p) in &q0[..5] {
            mt.recebe(c, p, 0);
        }
        assert!(mt.pedidos(1_000_000).is_empty());
    }

    #[test]
    fn com_ida_e_volta_medida_pede_de_novo_mais_cedo() {
        let mut mt = Montador::new(10_000_000);
        mt.rtt_us = 1_000; // rede local: 2× a ida e volta, mas nunca menos de 5 ms
        let q0 = pacotes(0, 30_000, 0.05);
        for (c, p) in &q0[..10] {
            mt.recebe(c, p, 0);
        }
        let vezes: Vec<u64> = (25_000..60_000)
            .step_by(500)
            .filter(|&t| !mt.pedidos(t).is_empty())
            .collect();
        assert_eq!(vezes, vec![25_000, 30_000, 35_000, 40_000]);
    }

    #[test]
    fn ida_e_volta_e_suavizada() {
        let mut mt = Montador::new(60_000);
        mt.amostra_rtt(1_000, 9_000); // 8 ms
        assert_eq!(mt.rtt_us, 8_000);
        mt.amostra_rtt(1_000, 17_000); // 16 ms: anda 1/8 do caminho
        assert_eq!(mt.rtt_us, 9_000);
        mt.amostra_rtt(0, 50_000); // pedido desconhecido: não conta
        assert_eq!(mt.rtt_us, 9_000);
    }

    #[test]
    fn quadro_sumido_para_de_pedir_no_limite() {
        let mut mt = Montador::new(10_000_000);
        for (c, p) in pacotes(0, 5000, 0.1).iter().chain(&pacotes(2, 5000, 0.1)) {
            mt.recebe(c, p, 0);
        }
        mt.colhe(0);
        let vezes: Vec<u64> = (0..400_000)
            .step_by(1_000)
            .filter(|&t| !mt.pedidos(t).is_empty())
            .collect();
        assert_eq!(vezes, vec![3_000, 43_000, 83_000, 123_000]);
    }
}
