//! Fatiamento de quadro + reparo Reed-Solomon.
//!
//! Um quadro de N bytes vira k pedaços originais (o último completado com zeros) + m pedaços de reparo.
//! Qualquer k dos k+m pedaços reconstroem o quadro: perde-se até m pacotes sem pedir nada de volta.

use crate::pacote::PEDACO;

/// Quantos pedaços de reparo usar pra `k` originais com a proporção `fec` (0.10 = 10%).
pub fn reparo_para(k: usize, fec: f64) -> usize {
    ((k as f64 * fec).ceil() as usize).clamp(1, 32_768usize.saturating_sub(k).max(1))
}

/// Devolve (originais, reparo). Cada pedaço tem exatamente PEDACO bytes.
pub fn fatia(quadro: &[u8], fec: f64) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let k = quadro.len().div_ceil(PEDACO).max(1);
    let mut originais: Vec<Vec<u8>> = quadro
        .chunks(PEDACO)
        .map(|c| {
            let mut v = c.to_vec();
            v.resize(PEDACO, 0);
            v
        })
        .collect();
    if originais.is_empty() {
        originais.push(vec![0; PEDACO]);
    }
    let m = reparo_para(k, fec);
    let reparo = reed_solomon_simd::encode(k, m, &originais).expect("parâmetros de FEC válidos");
    (originais, reparo)
}

/// Reconstrói os originais que faltam. `originais[i]` = Some se chegou.
/// `reparo` = (índice dentro do reparo, bytes). Devolve true se completou.
pub fn recupera(originais: &mut [Option<Vec<u8>>], m: usize, reparo: &[(usize, Vec<u8>)]) -> bool {
    let k = originais.len();
    let presentes = originais.iter().filter(|o| o.is_some()).count();
    if presentes == k {
        return true;
    }
    if presentes + reparo.len() < k {
        return false;
    }
    let orig_iter = originais
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.as_ref().map(|v| (i, v)));
    let rep_iter = reparo.iter().map(|(i, v)| (*i, v));
    match reed_solomon_simd::decode(k, m, orig_iter, rep_iter) {
        Ok(restaurados) => {
            for (i, v) in restaurados {
                if i < k {
                    originais[i] = Some(v);
                }
            }
            originais.iter().all(|o| o.is_some())
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn quadro_teste(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn recupera_com_perda_ate_m() {
        let q = quadro_teste(50_000); // 44 pedaços
        let (orig, rep) = fatia(&q, 0.10); // 5 de reparo
        assert_eq!(orig.len(), 44);
        assert_eq!(rep.len(), 5);
        let mut chegou: Vec<Option<Vec<u8>>> = orig.iter().cloned().map(Some).collect();
        for i in [0, 7, 20, 33, 43] {
            chegou[i] = None; // perde 5 originais
        }
        let rep_chegou: Vec<(usize, Vec<u8>)> = rep.iter().cloned().enumerate().collect();
        assert!(recupera(&mut chegou, rep.len(), &rep_chegou));
        let junto: Vec<u8> = chegou
            .into_iter()
            .flatten()
            .flatten()
            .take(q.len())
            .collect();
        assert_eq!(junto, q);
    }

    #[test]
    fn nao_recupera_com_perda_acima_de_m() {
        let q = quadro_teste(10_000); // 9 pedaços
        let (orig, rep) = fatia(&q, 0.10); // 1 de reparo
        let mut chegou: Vec<Option<Vec<u8>>> = orig.iter().cloned().map(Some).collect();
        chegou[1] = None;
        chegou[2] = None;
        let rep_chegou: Vec<(usize, Vec<u8>)> = rep.iter().cloned().enumerate().collect();
        assert!(!recupera(&mut chegou, rep.len(), &rep_chegou));
    }
}
