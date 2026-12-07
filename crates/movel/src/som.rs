//! Som do PC no celular. O Windows manda o som do sistema em pacotes Opus de 10 ms (estéreo,
//! 48 kHz) pela mesma sessão cifrada (`tela/src/audio`). Aqui: fila curta pra desembaralhar,
//! decodificação e PCM pronto pro `AudioTrack` do app.
//!
//! Atraso é o que mais incomoda num acesso remoto: a fila começa a tocar com 40 ms e, se passar de
//! 150 ms (rede que soltou uma rajada), pula para perto do fim em vez de acumular. Pacote que não
//! chegou vira PLC do Opus (o som "preenche" sem estalo).

use opus2::{Channels, Decoder};
use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use std::collections::BTreeMap;

pub const AUDIO: u8 = 11;
pub const ESTADO_AUDIO: u8 = 12;
pub const TAXA: u32 = 48_000;
/// Amostras de 10 ms, os dois canais intercalados.
pub const AMOSTRAS: usize = 960;
const MAX_OPUS: usize = 1200;
/// Pacotes na fila antes de começar a tocar (40 ms).
const INICIO: usize = 4;
/// Passou disso (150 ms), descarta os mais velhos.
const MAX_FILA: usize = 15;

/// Pedido ao PC (mesmos bits de `audio::Settings::flags` no Windows): bit 0 = mandar o som,
/// bit 1 = deixar o PC mudo enquanto o som vai pro celular.
pub fn flags(ouvir: bool) -> u16 {
    u16::from(ouvir) | (u16::from(ouvir) << 1)
}

/// (fluxo, sequência, Opus)
pub fn le(p: &[u8]) -> Option<(u32, u32, &[u8])> {
    if tipo(p)? != AUDIO || p.len() <= 12 || p.len() > 12 + MAX_OPUS {
        return None;
    }
    Some((
        u32::from_le_bytes(p[4..8].try_into().ok()?),
        u32::from_le_bytes(p[8..12].try_into().ok()?),
        &p[12..],
    ))
}

/// Texto do PC sobre o som ("Áudio do sistema ativo"…).
pub fn le_estado(p: &[u8]) -> Option<String> {
    if tipo(p)? != ESTADO_AUDIO || p.len() < 5 || p.len() > 805 {
        return None;
    }
    let s: String = std::str::from_utf8(&p[5..]).ok()?.chars().filter(|c| !c.is_control()).collect();
    Some(s)
}

/// Mesmo formato do `audio::packet` do Windows (usado pelo PC simulado e nos testes).
pub fn pacote(fluxo: u32, seq: u32, opus: &[u8]) -> Vec<u8> {
    let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, AUDIO];
    p.extend_from_slice(&fluxo.to_le_bytes());
    p.extend_from_slice(&seq.to_le_bytes());
    p.extend_from_slice(opus);
    p
}

#[derive(Default)]
pub struct Som {
    dec: Option<Decoder>,
    fluxo: Option<u32>,
    /// Próximo a tocar (None = juntando a fila inicial).
    proximo: Option<u32>,
    fila: BTreeMap<u32, Vec<u8>>,
    pub recebidos: u64,
    pub tocados: u64,
    /// Buracos cobertos pelo PLC.
    pub preenchidos: u64,
    /// Pacotes jogados fora para não acumular atraso.
    pub descartados: u64,
}

impl Som {
    /// Esquece tudo (desligou o som, sessão nova).
    pub fn zera(&mut self) {
        *self = Self::default();
    }

    pub fn poe(&mut self, fluxo: u32, seq: u32, opus: &[u8]) {
        if self.fluxo != Some(fluxo) {
            // O PC reabriu a captura: decodificador e fila novos.
            let (r, t) = (self.recebidos, self.tocados);
            self.zera();
            (self.recebidos, self.tocados) = (r, t);
            self.fluxo = Some(fluxo);
        }
        if let Some(prox) = self.proximo {
            let d = seq.wrapping_sub(prox) as i32;
            if d < 0 {
                return; // chegou tarde: o lugar dele já tocou (como PLC)
            }
            if d > 1000 {
                // Salto enorme (PC reiniciou a contagem): recomeça a fila.
                self.fila.clear();
                self.proximo = None;
            }
        }
        self.recebidos += 1;
        self.fila.entry(seq).or_insert_with(|| opus.to_vec());
        while self.fila.len() > MAX_FILA {
            self.fila.pop_first();
            self.descartados += 1;
            // Pula pra perto do fim: fica só a fila inicial.
            while self.fila.len() > INICIO {
                self.fila.pop_first();
                self.descartados += 1;
            }
            self.proximo = self.fila.keys().next().copied();
        }
    }

    /// 10 ms de PCM (i16 estéreo intercalado) em `saida`. false = nada pra tocar agora (fila
    /// juntando ou vazia): quem chama toca silêncio ou espera.
    pub fn tira(&mut self, saida: &mut [i16; AMOSTRAS]) -> bool {
        if self.proximo.is_none() {
            if self.fila.len() < INICIO {
                return false;
            }
            self.proximo = self.fila.keys().next().copied();
        }
        if self.fila.is_empty() {
            // Acabou o que tinha: volta a juntar (a rede parou ou o PC ficou em silêncio).
            self.proximo = None;
            return false;
        }
        let Some(prox) = self.proximo else {
            return false;
        };
        self.proximo = Some(prox.wrapping_add(1));
        if self.dec.is_none() {
            self.dec = Decoder::new(TAXA, Channels::Stereo).ok();
        }
        let Some(dec) = self.dec.as_mut() else {
            return false;
        };
        let opus = self.fila.remove(&prox);
        if opus.is_none() {
            self.preenchidos += 1;
        }
        let n = dec
            .decode(opus.as_deref().unwrap_or(&[]), saida, false)
            .unwrap_or(0);
        if n * 2 < AMOSTRAS {
            saida[n * 2..].fill(0);
        }
        self.tocados += 1;
        true
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use opus2::{Application, Encoder};

    /// Tom de 440 Hz em pacotes de 10 ms, como o PC manda.
    fn tom(n: usize) -> Vec<Vec<u8>> {
        let mut enc = Encoder::new(TAXA, Channels::Stereo, Application::LowDelay).unwrap();
        (0..n)
            .map(|k| {
                let pcm: Vec<i16> = (0..AMOSTRAS)
                    .map(|i| {
                        let t = (k * AMOSTRAS / 2 + i / 2) as f32 / TAXA as f32;
                        ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16
                    })
                    .collect();
                let mut out = vec![0u8; MAX_OPUS];
                let n = enc.encode(&pcm, &mut out).unwrap();
                out.truncate(n);
                out
            })
            .collect()
    }

    fn energia(s: &[i16]) -> f64 {
        s.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / s.len() as f64
    }

    #[test]
    fn pacote_do_windows_ida_e_volta() {
        let p = pacote(7, 9, &[1, 2, 3]);
        assert_eq!(&p[..4], &[MAGIA[0], MAGIA[1], VERSAO, AUDIO]);
        assert_eq!(le(&p), Some((7, 9, &[1u8, 2, 3][..])));
        assert_eq!(le(&p[..12]), None, "sem Opus");
        assert_eq!(le(&pacote(1, 1, &[0; MAX_OPUS + 1])), None, "grande demais");
        let mut e = vec![MAGIA[0], MAGIA[1], VERSAO, ESTADO_AUDIO, 1];
        e.extend_from_slice("Áudio ativo\n".as_bytes());
        assert_eq!(le_estado(&e).as_deref(), Some("Áudio ativo"));
        assert_eq!(flags(true), 3);
        assert_eq!(flags(false), 0);
    }

    #[test]
    fn toca_em_ordem_mesmo_embaralhado_e_com_som_de_verdade() {
        let pcts = tom(20);
        let mut s = Som::default();
        let mut buf = [0i16; AMOSTRAS];
        for &i in &[1usize, 0, 3, 2] {
            s.poe(5, 100 + i as u32, &pcts[i]);
        }
        let mut tocou = Vec::new();
        for _ in 0..4 {
            assert!(s.tira(&mut buf));
            tocou.extend_from_slice(&buf);
        }
        assert_eq!(s.preenchidos, 0);
        assert!(energia(&tocou[AMOSTRAS..]) > 1e6, "o tom saiu ({})", energia(&tocou));
        assert!(!s.tira(&mut buf), "acabou: volta a juntar");
    }

    #[test]
    fn espera_juntar_40_ms_antes_de_tocar() {
        let pcts = tom(4);
        let mut s = Som::default();
        let mut buf = [0i16; AMOSTRAS];
        for (i, p) in pcts.iter().take(3).enumerate() {
            s.poe(1, i as u32, p);
            assert!(!s.tira(&mut buf));
        }
        s.poe(1, 3, &pcts[3]);
        assert!(s.tira(&mut buf));
    }

    #[test]
    fn perdido_vira_plc_e_atrasado_e_ignorado() {
        let pcts = tom(8);
        let mut s = Som::default();
        let mut buf = [0i16; AMOSTRAS];
        for i in [0usize, 1, 2, 4, 5] {
            s.poe(1, i as u32, &pcts[i]);
        }
        for _ in 0..5 {
            assert!(s.tira(&mut buf));
        }
        assert_eq!(s.preenchidos, 1, "o 3 nunca chegou");
        s.poe(1, 3, &pcts[3]);
        assert!(!s.fila.contains_key(&3), "o 3 chegou depois da vez dele");
    }

    #[test]
    fn rajada_nao_acumula_atraso() {
        let pcts = tom(40);
        let mut s = Som::default();
        for (i, p) in pcts.iter().enumerate() {
            s.poe(1, i as u32, p);
        }
        assert!(s.fila.len() <= MAX_FILA, "{}", s.fila.len());
        let mut buf = [0i16; AMOSTRAS];
        assert!(s.tira(&mut buf));
        assert!(s.descartados > 0);
        // Depois do pulo, toca do fim: no máximo 150 ms de atraso.
        let restantes = s.fila.len();
        assert!(restantes < MAX_FILA);
    }

    #[test]
    fn fluxo_novo_recomeca() {
        let pcts = tom(10);
        let mut s = Som::default();
        let mut buf = [0i16; AMOSTRAS];
        for i in 0..5 {
            s.poe(1, i, &pcts[i as usize]);
        }
        assert!(s.tira(&mut buf));
        for i in 0..4 {
            s.poe(2, 500 + i, &pcts[i as usize]);
        }
        assert!(s.tira(&mut buf), "o fluxo novo toca desde o começo");
        assert_eq!(s.proximo, Some(501));
    }
}
