//! Lado de quem recebe: junta os pedaços, usa o reparo quando falta algum e entrega os quadros EM ORDEM.
//! Quadro que não fica pronto até o prazo é dado como perdido e o fluxo segue
//! (em vídeo ao vivo, esperar um quadro velho é pior que pular).

use crate::fec;
use crate::pacote::{CabDado, PEDACO};
use std::collections::BTreeMap;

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
        }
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
        });
        if e.pronto.is_some() || e.k != k || e.m != m {
            return;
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
            if agora.saturating_sub(desde) < self.prazo_us {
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
    use crate::pacote::CAB_DADO;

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
}
