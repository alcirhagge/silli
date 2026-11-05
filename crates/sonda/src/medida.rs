//! Relógio e estatística de recepção.

use std::sync::OnceLock;
use std::time::Instant;

/// Microssegundos desde que o programa começou (relógio monotônico de alta resolução).
pub fn agora_us() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Percentil de uma lista JÁ ordenada.
pub fn percentil<T: Copy>(ordenado: &[T], p: f64) -> Option<T> {
    if ordenado.is_empty() {
        return None;
    }
    let i = ((ordenado.len() - 1) as f64 * p).round() as usize;
    Some(ordenado[i.min(ordenado.len() - 1)])
}

const SEQ_MAX: usize = 20_000_000;

/// Contabiliza os pacotes de uma rajada recebida.
#[derive(Default)]
pub struct Recepcao {
    visto: Vec<bool>,
    maior_seq: Option<u32>,
    recebidos: u64,
    bytes: u64,
    duplicados: u64,
    fora_de_ordem: u64,
    primeira_us: u64,
    ultima_us: u64,
    /// chegada (relógio de quem recebe) - envio (relógio de quem manda).
    /// O valor absoluto não significa nada (relógios diferentes); a VARIAÇÃO é a fila na rede.
    atrasos: Vec<i64>,
}

impl Recepcao {
    pub fn registra(&mut self, seq: u32, ts_envio: u64, chegada: u64, tamanho: usize) {
        let i = seq as usize;
        if i >= SEQ_MAX {
            return;
        }
        if i >= self.visto.len() {
            self.visto.resize(i + 1, false);
        }
        if self.visto[i] {
            self.duplicados += 1;
            return;
        }
        self.visto[i] = true;
        match self.maior_seq {
            Some(m) if seq < m => self.fora_de_ordem += 1,
            _ => self.maior_seq = Some(seq),
        }
        if self.recebidos == 0 {
            self.primeira_us = chegada;
        }
        self.ultima_us = chegada;
        self.recebidos += 1;
        self.bytes += tamanho as u64;
        self.atrasos.push(chegada as i64 - ts_envio as i64);
    }

    pub fn recebidos(&self) -> u64 {
        self.recebidos
    }

    pub fn resumo(&self) -> Resumo {
        let mut r = Resumo {
            recebidos: self.recebidos,
            bytes: self.bytes,
            duplicados: self.duplicados,
            fora_de_ordem: self.fora_de_ordem,
            duracao_us: self.ultima_us.saturating_sub(self.primeira_us),
            ..Default::default()
        };
        if let Some(&min) = self.atrasos.iter().min() {
            let mut fila: Vec<u64> = self.atrasos.iter().map(|a| (a - min) as u64).collect();
            fila.sort_unstable();
            r.fila_p50 = percentil(&fila, 0.50).unwrap_or(0);
            r.fila_p95 = percentil(&fila, 0.95).unwrap_or(0);
            r.fila_p99 = percentil(&fila, 0.99).unwrap_or(0);
            r.fila_max = *fila.last().unwrap_or(&0);
        }
        r
    }
}

/// Resumo de uma rajada. A "fila" é quanto cada pacote atrasou além do pacote mais rápido (µs).
#[derive(Default, Clone, Copy, Debug)]
pub struct Resumo {
    pub recebidos: u64,
    pub bytes: u64,
    pub duplicados: u64,
    pub fora_de_ordem: u64,
    pub duracao_us: u64,
    pub fila_p50: u64,
    pub fila_p95: u64,
    pub fila_p99: u64,
    pub fila_max: u64,
}

impl Resumo {
    fn campos(&self) -> [u64; 9] {
        [
            self.recebidos,
            self.bytes,
            self.duplicados,
            self.fora_de_ordem,
            self.duracao_us,
            self.fila_p50,
            self.fila_p95,
            self.fila_p99,
            self.fila_max,
        ]
    }

    pub fn bytes_le(&self) -> Vec<u8> {
        self.campos().iter().flat_map(|c| c.to_le_bytes()).collect()
    }

    pub fn de(b: &[u8]) -> Option<Self> {
        if b.len() < 72 {
            return None;
        }
        let c = |i: usize| u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
        Some(Self {
            recebidos: c(0),
            bytes: c(1),
            duplicados: c(2),
            fora_de_ordem: c(3),
            duracao_us: c(4),
            fila_p50: c(5),
            fila_p95: c(6),
            fila_p99: c(7),
            fila_max: c(8),
        })
    }

    pub fn mbps(&self) -> f64 {
        if self.duracao_us == 0 {
            return 0.0;
        }
        self.bytes as f64 * 8.0 / self.duracao_us as f64
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conta_perda_ordem_e_duplicado() {
        let mut r = Recepcao::default();
        r.registra(0, 0, 100, 1000);
        r.registra(2, 20, 130, 1000);
        r.registra(1, 10, 140, 1000); // fora de ordem
        r.registra(1, 10, 150, 1000); // duplicado
        let s = r.resumo();
        assert_eq!(s.recebidos, 3);
        assert_eq!(s.fora_de_ordem, 1);
        assert_eq!(s.duplicados, 1);
        // atrasos: 100, 110, 130 -> fila 0, 10, 30
        assert_eq!(s.fila_max, 30);
        assert_eq!(s.fila_p50, 10);
    }

    #[test]
    fn resumo_ida_e_volta() {
        let mut r = Recepcao::default();
        for i in 0..10 {
            r.registra(i, i as u64 * 10, i as u64 * 10 + 5, 1200);
        }
        let s = r.resumo();
        let s2 = Resumo::de(&s.bytes_le()).unwrap();
        assert_eq!(s2.recebidos, 10);
        assert_eq!(s2.bytes, 12000);
        assert_eq!(s2.duracao_us, 90);
    }
}
