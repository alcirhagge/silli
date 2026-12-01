//! Controle de ritmo do emissor.
//!
//! Regra de ouro (aprendida na sonda): a fila cresce MUITO antes da perda aparecer.
//! A 400 Mbps a fila foi de 3 ms pra 111 ms com perda ainda baixa. Então quem manda aqui é o atraso.
//!
//!   fila > 25 ms ou perda > 15%  → freia (−25%, no máximo a cada 250 ms)
//!   fila > 10 ms                 → segura
//!   senão, com perda baixa       → sobe +3% a cada retorno (~50 ms ⇒ ~1,8× por segundo)
//!
//! O FEC acompanha a perda suavizada: 5% de reparo no mínimo, até 50%.

use crate::pacote::Retorno;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Estado {
    Sobe,
    Segura,
    Freia,
}

impl Estado {
    pub fn nome(self) -> &'static str {
        match self {
            Estado::Sobe => "sobe",
            Estado::Segura => "segura",
            Estado::Freia => "freia",
        }
    }
}

pub struct Controle {
    pub alvo_bps: f64,
    pub min_bps: f64,
    pub max_bps: f64,
    pub fec: f64,
    pub estado: Estado,
    perda_suave: f64,
    ultimo_corte: Option<u64>,
}

pub const FILA_FREIA_US: u32 = 25_000;
pub const FILA_SEGURA_US: u32 = 10_000;

impl Controle {
    pub fn new(inicial_bps: f64, min_bps: f64, max_bps: f64) -> Self {
        Self {
            alvo_bps: inicial_bps.clamp(min_bps, max_bps),
            min_bps,
            max_bps,
            fec: 0.05,
            estado: Estado::Sobe,
            perda_suave: 0.0,
            ultimo_corte: None,
        }
    }

    pub fn retorno(&mut self, r: &Retorno, agora: u64) {
        let perda = r.perda();
        self.perda_suave = 0.85 * self.perda_suave + 0.15 * perda;

        if r.fila_us > FILA_FREIA_US || perda > 0.15 {
            let pode = self
                .ultimo_corte
                .is_none_or(|t| agora.saturating_sub(t) > 250_000);
            if pode {
                self.alvo_bps *= 0.75;
                self.ultimo_corte = Some(agora);
            }
            self.estado = Estado::Freia;
        } else if r.fila_us > FILA_SEGURA_US {
            self.estado = Estado::Segura;
        } else if self.perda_suave < 0.05 {
            self.alvo_bps *= 1.03;
            self.estado = Estado::Sobe;
        } else {
            self.estado = Estado::Segura;
        }
        self.alvo_bps = self.alvo_bps.clamp(self.min_bps, self.max_bps);
        self.fec = (0.05 + self.perda_suave * 3.0).clamp(0.05, 0.5);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn r(fila_us: u32, perdidos: u32) -> Retorno {
        Retorno {
            esperados: 100,
            recebidos: 100 - perdidos,
            fila_us,
            ..Default::default()
        }
    }

    #[test]
    fn sobe_com_rede_folgada() {
        let mut c = Controle::new(10e6, 1e6, 100e6);
        for i in 0..20 {
            c.retorno(&r(500, 0), i * 50_000);
        }
        assert!(c.alvo_bps > 15e6);
        assert_eq!(c.estado, Estado::Sobe);
    }

    #[test]
    fn freia_quando_a_fila_cresce_mesmo_sem_perda() {
        let mut c = Controle::new(80e6, 1e6, 100e6);
        c.retorno(&r(40_000, 0), 1_000_000);
        assert!((c.alvo_bps - 60e6).abs() < 1.0);
        // segundo retorno ruim logo em seguida não corta de novo (espera 250 ms)
        c.retorno(&r(40_000, 0), 1_050_000);
        assert!((c.alvo_bps - 60e6).abs() < 1.0);
        c.retorno(&r(40_000, 0), 1_300_000);
        assert!((c.alvo_bps - 45e6).abs() < 1.0);
    }

    #[test]
    fn segura_na_zona_cinza_e_respeita_teto() {
        let mut c = Controle::new(99e6, 1e6, 100e6);
        c.retorno(&r(15_000, 0), 0);
        assert_eq!(c.estado, Estado::Segura);
        for i in 1..10 {
            c.retorno(&r(100, 0), i * 50_000);
        }
        assert_eq!(c.alvo_bps, 100e6);
    }

    #[test]
    fn fec_acompanha_a_perda() {
        let mut c = Controle::new(10e6, 1e6, 100e6);
        for i in 0..30 {
            c.retorno(&r(100, 5), i * 50_000);
        }
        assert!(c.fec > 0.15 && c.fec < 0.25, "fec {}", c.fec);
    }
}
