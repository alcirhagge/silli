use std::sync::OnceLock;
use std::time::Instant;

/// Microssegundos desde que o programa começou (monotônico, alta resolução).
pub fn agora_us() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Mínimo móvel do atraso de mão única (chegada local − envio remoto).
/// Os relógios dos dois PCs não estão sincronizados, então o valor absoluto não vale nada;
/// o que vale é quanto cada pacote ficou ACIMA do mínimo recente = fila na rede.
/// Janela em baldes de 1 s pra acompanhar a deriva entre os relógios.
pub struct BaseMinima {
    baldes: [i64; 5],
    balde_atual: u64,
}

impl Default for BaseMinima {
    fn default() -> Self {
        Self {
            baldes: [i64::MAX; 5],
            balde_atual: 0,
        }
    }
}

impl BaseMinima {
    /// Registra um atraso e devolve a fila (atraso − mínimo da janela), em µs.
    pub fn registra(&mut self, atraso: i64, agora: u64) -> u64 {
        let balde = agora / 1_000_000;
        while self.balde_atual < balde {
            self.balde_atual += 1;
            self.baldes[(self.balde_atual % 5) as usize] = i64::MAX;
        }
        let i = (balde % 5) as usize;
        self.baldes[i] = self.baldes[i].min(atraso);
        let min = *self.baldes.iter().min().unwrap();
        (atraso - min).max(0) as u64
    }
}

/// Pede ao Windows timer de 1 ms (o padrão é ~15,6 ms, o que faz um `sleep(1ms)` virar 15 ms).
#[cfg(windows)]
pub fn timer_fino() {
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(periodo: u32) -> u32;
    }
    unsafe {
        timeBeginPeriod(1);
    }
}

#[cfg(not(windows))]
pub fn timer_fino() {}

pub fn percentil(ordenado: &[u64], p: f64) -> u64 {
    if ordenado.is_empty() {
        return 0;
    }
    let i = ((ordenado.len() - 1) as f64 * p).round() as usize;
    ordenado[i.min(ordenado.len() - 1)]
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn fila_acima_do_minimo() {
        let mut b = BaseMinima::default();
        assert_eq!(b.registra(1000, 0), 0);
        assert_eq!(b.registra(1500, 10), 500);
        assert_eq!(b.registra(900, 20), 0);
        assert_eq!(b.registra(1000, 30), 100);
        // depois de 6 s sem o mínimo antigo, a janela esquece o 900
        assert_eq!(b.registra(1200, 6_000_000), 0);
    }
}
