//! Criptografia da sessão: cada pacote vira
//!   "SI" versão CIFRADO · contador (u64) · ChaCha20-Poly1305(pacote original) · etiqueta (16)
//! - Uma chave por SENTIDO (combinadas no aperto de mão), então nonce = contador nunca se repete.
//! - O cabeçalho (12 bytes) entra como dado autenticado: mexeu, a etiqueta não confere.
//! - Janela anti-repetição: pacote já visto (ou velho demais) é descartado — ninguém "regrava" um
//!   clique capturado na rede.
//! Custo: ~28 bytes por pacote e ~1 GB/s por núcleo — irrelevante perto do vídeo.

use crate::pacote::{tipo, MAGIA, VERSAO};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit, Nonce};

pub const CIFRADO: u8 = 10;
const CAB: usize = 12;
const JANELA: u64 = 4096;

pub struct Cifra {
    envia: ChaCha20Poly1305,
    recebe: ChaCha20Poly1305,
    contador: u64,
    maior: Option<u64>,
    vistos: Vec<u64>, // bitmap de JANELA bits atrás do maior
}

fn nonce(c: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&c.to_le_bytes());
    Nonce::from(n)
}

impl Cifra {
    /// `envia`/`recebe`: chaves de 32 bytes deste lado (o outro lado usa as mesmas, trocadas).
    pub fn nova(envia: [u8; 32], recebe: [u8; 32]) -> Self {
        Self {
            envia: ChaCha20Poly1305::new(&Key::from(envia)),
            recebe: ChaCha20Poly1305::new(&Key::from(recebe)),
            contador: 0,
            maior: None,
            vistos: vec![0; (JANELA / 64) as usize],
        }
    }

    pub fn sela(&mut self, claro: &[u8]) -> Vec<u8> {
        let c = self.contador;
        self.contador += 1;
        let mut cab = [0u8; CAB];
        cab[0..2].copy_from_slice(&MAGIA);
        cab[2] = VERSAO;
        cab[3] = CIFRADO;
        cab[4..12].copy_from_slice(&c.to_le_bytes());
        let ct = self
            .envia
            .encrypt(
                &nonce(c),
                Payload {
                    msg: claro,
                    aad: &cab,
                },
            )
            .expect("cifrar não falha");
        let mut v = Vec::with_capacity(CAB + ct.len());
        v.extend_from_slice(&cab);
        v.extend_from_slice(&ct);
        v
    }

    fn ja_visto(&self, c: u64) -> bool {
        match self.maior {
            None => false,
            Some(m) if c > m => false,
            Some(m) if m - c >= JANELA => true, // velho demais: trata como repetido
            Some(m) => {
                let d = m - c;
                self.vistos[(d / 64) as usize] & (1 << (d % 64)) != 0
            }
        }
    }

    fn marca(&mut self, c: u64) {
        match self.maior {
            Some(m) if c <= m => {
                let d = m - c;
                self.vistos[(d / 64) as usize] |= 1 << (d % 64);
            }
            _ => {
                // novo maior: desliza a janela
                let desloca = self.maior.map_or(JANELA, |m| c - m);
                if desloca >= JANELA {
                    self.vistos.iter_mut().for_each(|w| *w = 0);
                } else {
                    // Desloca o bitmap em `desloca` bits (bit d = distância d do maior), palavra a palavra.
                    let (ws, bs) = ((desloca / 64) as usize, (desloca % 64) as u32);
                    let n = self.vistos.len();
                    for i in (0..n).rev() {
                        let a = if i >= ws { self.vistos[i - ws] } else { 0 };
                        let b = if bs > 0 && i > ws {
                            self.vistos[i - ws - 1] >> (64 - bs)
                        } else {
                            0
                        };
                        self.vistos[i] = if bs > 0 { (a << bs) | b } else { a };
                    }
                }
                self.vistos[0] |= 1;
                self.maior = Some(c);
            }
        }
    }

    /// Abre um pacote CIFRADO. None se não é cifrado, foi adulterado ou é repetição.
    pub fn abre(&mut self, b: &[u8]) -> Option<Vec<u8>> {
        if tipo(b)? != CIFRADO || b.len() < CAB + 16 {
            return None;
        }
        let c = u64::from_le_bytes(b[4..12].try_into().ok()?);
        if self.ja_visto(c) {
            return None;
        }
        let claro = self
            .recebe
            .decrypt(
                &nonce(c),
                Payload {
                    msg: &b[CAB..],
                    aad: &b[..CAB],
                },
            )
            .ok()?;
        self.marca(c);
        Some(claro)
    }
}

pub fn eh_cifrado(b: &[u8]) -> bool {
    tipo(b) == Some(CIFRADO)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn par() -> (Cifra, Cifra) {
        (Cifra::nova([1; 32], [2; 32]), Cifra::nova([2; 32], [1; 32]))
    }

    #[test]
    fn ida_e_volta_e_adulteracao() {
        let (mut a, mut b) = par();
        let p = a.sela(b"clique em (10,20)");
        assert_eq!(b.abre(&p).as_deref(), Some(&b"clique em (10,20)"[..]));
        let mut ruim = a.sela(b"oi");
        let n = ruim.len();
        ruim[n - 1] ^= 1; // mexe na etiqueta
        assert!(b.abre(&ruim).is_none());
        let mut ruim2 = a.sela(b"oi");
        ruim2[5] ^= 1; // mexe no contador (dado autenticado)
        assert!(b.abre(&ruim2).is_none());
    }

    #[test]
    fn repeticao_e_fora_de_ordem() {
        let (mut a, mut b) = par();
        let p: Vec<Vec<u8>> = (0..10).map(|i| a.sela(&[i])).collect();
        assert!(b.abre(&p[5]).is_some());
        assert!(b.abre(&p[5]).is_none(), "repetido tem que ser descartado");
        assert!(
            b.abre(&p[2]).is_some(),
            "fora de ordem (dentro da janela) passa"
        );
        assert!(b.abre(&p[9]).is_some());
        assert!(b.abre(&p[2]).is_none());
        // chave errada não abre
        let mut c = Cifra::nova([9; 32], [9; 32]);
        assert!(c.abre(&a.sela(b"x")).is_none());
    }

    #[test]
    fn janela_desliza() {
        let (mut a, mut b) = par();
        let velho = a.sela(b"velho");
        for _ in 0..5000 {
            let p = a.sela(b"x");
            assert!(b.abre(&p).is_some());
        }
        assert!(b.abre(&velho).is_none(), "fora da janela é descartado");
    }

    #[test]
    fn saltos_grandes_e_pequenos_na_janela() {
        let (mut a, mut b) = par();
        let p: Vec<Vec<u8>> = (0..400).map(|i| a.sela(&[(i % 256) as u8])).collect();
        // chega com saltos (perda) e depois os atrasados
        for i in [0usize, 1, 70, 71, 200, 399] {
            assert!(b.abre(&p[i]).is_some(), "{i}");
        }
        for i in [2usize, 69, 150, 300, 398] {
            assert!(b.abre(&p[i]).is_some(), "atrasado {i}");
        }
        for i in [0usize, 1, 70, 71, 200, 399, 2, 69, 150, 300, 398] {
            assert!(b.abre(&p[i]).is_none(), "repetido {i}");
        }
    }
}
