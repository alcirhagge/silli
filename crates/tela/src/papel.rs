//! Prévia das conexões salvas: uma miniatura do PAPEL DE PAREDE do PC acessado. Nunca é um print:
//! as janelas abertas não aparecem.
//!
//!   quem vê     → PEDE                                   (repete até chegar; versão antiga ignora)
//!   PC acessado → PARTE(id, índice, total, pedaço do JPEG)
//!
//! Só anda dentro da sessão autenticada e cifrada. Quem lê o papel de parede é a janela do Silli, no
//! usuário de quem está no PC; o serviço (SYSTEM) só repassa os pacotes e nunca abre a imagem.

use crate::anfitriao::EstadoAnfitriao;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};
use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub const PEDE: u8 = 26;
pub const PARTE: u8 = 27;

pub const LARGURA: u32 = 320;
pub const ALTURA: u32 = 180;
/// Cabe folgado na fila de mensagens da sessão (64 pacotes).
const MAX_JPEG: usize = 32 * 1024;
const PEDACO: usize = 700;
const MAX_PARTES: usize = MAX_JPEG.div_ceil(PEDACO);
const CAB: usize = 12;

#[derive(Debug, PartialEq, Eq)]
pub enum Pacote<'a> {
    Pede,
    Parte {
        id: u32,
        indice: u16,
        total: u16,
        dados: &'a [u8],
    },
}

pub fn pede() -> Vec<u8> {
    vec![MAGIA[0], MAGIA[1], VERSAO, PEDE]
}

pub fn le(p: &[u8]) -> Option<Pacote<'_>> {
    match tipo(p)? {
        PEDE if p.len() == 4 => Some(Pacote::Pede),
        PARTE if p.len() > CAB && p.len() <= CAB + PEDACO => {
            let id = u32::from_le_bytes(p[4..8].try_into().ok()?);
            let indice = u16::from_le_bytes([p[8], p[9]]);
            let total = u16::from_le_bytes([p[10], p[11]]);
            // Só o último pedaço pode vir incompleto.
            let cheio = p.len() == CAB + PEDACO;
            (total as usize <= MAX_PARTES && indice < total && (cheio || indice + 1 == total))
                .then_some(Pacote::Parte {
                    id,
                    indice,
                    total,
                    dados: &p[CAB..],
                })
        }
        _ => None,
    }
}

/// O id sai do conteúdo: partes de imagens diferentes não se misturam.
fn id_de(jpeg: &[u8]) -> u32 {
    let h = Sha256::digest(jpeg);
    u32::from_le_bytes([h[0], h[1], h[2], h[3]])
}

fn partes(jpeg: &[u8]) -> Vec<Vec<u8>> {
    if jpeg.is_empty() || jpeg.len() > MAX_JPEG {
        return Vec::new();
    }
    let (id, total) = (id_de(jpeg), jpeg.len().div_ceil(PEDACO) as u16);
    jpeg.chunks(PEDACO)
        .enumerate()
        .map(|(i, dados)| {
            let mut p = vec![MAGIA[0], MAGIA[1], VERSAO, PARTE];
            p.extend_from_slice(&id.to_le_bytes());
            p.extend_from_slice(&(i as u16).to_le_bytes());
            p.extend_from_slice(&total.to_le_bytes());
            p.extend_from_slice(dados);
            p
        })
        .collect()
}

/// Junta as partes (fora de ordem, repetidas, de mais de um envio).
#[derive(Default)]
pub struct Recebe {
    id: u32,
    total: u16,
    partes: BTreeMap<u16, Vec<u8>>,
}

impl Recebe {
    /// Some(JPEG) quando a última parte que faltava chega e o conteúdo confere.
    pub fn parte(&mut self, id: u32, indice: u16, total: u16, dados: &[u8]) -> Option<Vec<u8>> {
        if (self.id, self.total) != (id, total) {
            (self.id, self.total) = (id, total);
            self.partes.clear();
        }
        self.partes.insert(indice, dados.to_vec());
        if self.partes.len() < total as usize {
            return None;
        }
        let jpeg = std::mem::take(&mut self.partes)
            .into_values()
            .collect::<Vec<_>>()
            .concat();
        (id_de(&jpeg) == id).then_some(jpeg)
    }
}

/// Abre a miniatura recebida. Ela vem de outro PC: só JPEG e só até o tamanho combinado.
pub fn abre(jpeg: &[u8]) -> Option<image::RgbaImage> {
    if jpeg.len() > MAX_JPEG {
        return None;
    }
    let mut leitor = ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
    let mut limites = Limits::default();
    limites.max_image_width = Some(LARGURA);
    limites.max_image_height = Some(ALTURA);
    limites.max_alloc = Some(4 << 20);
    leitor.limits(limites);
    Some(leitor.decode().ok()?.to_rgba8())
}

/// Corta no formato da miniatura e comprime até caber.
fn reduz(imagem: &DynamicImage) -> Option<Vec<u8>> {
    let mini = imagem
        .resize_to_fill(LARGURA, ALTURA, FilterType::Triangle)
        .to_rgb8();
    [82, 65, 45, 25].into_iter().find_map(|qualidade| {
        let mut jpeg = Vec::new();
        mini.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, qualidade))
            .ok()?;
        (jpeg.len() <= MAX_JPEG).then_some(jpeg)
    })
}

/// Miniatura de um arquivo de imagem. O formato vem do conteúdo, não da extensão.
pub fn miniatura(arquivo: &Path) -> Option<Vec<u8>> {
    let mut leitor = ImageReader::open(arquivo)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limites = Limits::default();
    limites.max_image_width = Some(20_000);
    limites.max_image_height = Some(20_000);
    limites.max_alloc = Some(512 << 20);
    leitor.limits(limites);
    reduz(&leitor.decode().ok()?)
}

/// O papel de parede em uso, perguntado ao Windows (o registro pode estar desatualizado).
/// None = cor sólida ou nenhum.
pub fn em_uso() -> Option<PathBuf> {
    use windows::core::PWSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};

    /// Copia o texto e devolve a memória ao Windows.
    unsafe fn texto(p: PWSTR) -> Option<String> {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty())
    }

    unsafe {
        let iniciou = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let achado = (|| {
            let api: IDesktopWallpaper =
                CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
            // Com imagens diferentes por monitor, o pedido geral volta vazio: usa o primeiro com imagem.
            if let Some(s) = api.GetWallpaper(None).ok().and_then(|p| texto(p)) {
                return Some(s);
            }
            (0..api.GetMonitorDevicePathCount().ok()?).find_map(|i| {
                let id = api.GetMonitorDevicePathAt(i).ok()?;
                let caminho = api.GetWallpaper(id).ok().and_then(|p| texto(p));
                CoTaskMemFree(Some(id.0 as *const _));
                caminho
            })
        })();
        if iniciou {
            CoUninitialize();
        }
        achado.map(PathBuf::from)
    }
}

/// Tira da fila os pedidos de prévia. true = alguém em sessão pediu.
fn tem_pedido(e: &mut EstadoAnfitriao) -> bool {
    let antes = e.extensoes.len();
    e.extensoes.retain(|p| le(p) != Some(Pacote::Pede));
    let pediu = std::mem::take(&mut e.pede_papel) || e.extensoes.len() != antes;
    pediu && e.em_sessao.is_some()
}

/// Responde aos pedidos de prévia. Roda fora da janela, que para de se atualizar minimizada.
pub fn vigia(estado: Arc<Mutex<EstadoAnfitriao>>) {
    let responde = move || {
        let mut ultima: Option<Instant> = None;
        let mut pronta: Option<(PathBuf, Option<SystemTime>, Vec<Vec<u8>>)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(200));
            if !estado.lock().is_ok_and(|mut e| tem_pedido(&mut e))
                || ultima.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
            {
                continue;
            }
            let Some(arquivo) = em_uso() else { continue };
            let data = arquivo.metadata().and_then(|m| m.modified()).ok();
            if !matches!(&pronta, Some((a, d, _)) if *a == arquivo && *d == data) {
                let pacotes = miniatura(&arquivo).map_or_else(Vec::new, |j| partes(&j));
                pronta = Some((arquivo, data, pacotes));
            }
            let Some((_, _, pacotes)) = &pronta else {
                continue;
            };
            // Aos poucos, para não tomar a vez do chat, do texto copiado e dos arquivos.
            for lote in pacotes.chunks(7) {
                match estado.lock() {
                    Ok(mut e) if e.em_sessao.is_some() && e.extensoes_saida.len() < 32 => {
                        e.extensoes_saida.extend(lote.iter().cloned());
                    }
                    _ => break, // quem vê pede de novo
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            ultima = Some(Instant::now());
        }
    };
    let _ = std::thread::Builder::new()
        .name("papel-de-parede".into())
        .spawn(responde);
}

#[cfg(test)]
mod testes {
    use super::*;
    use image::{Rgb, RgbImage};

    /// Ruído colorido: o pior caso para o JPEG.
    fn ruido(w: u32, h: u32) -> DynamicImage {
        let mut x = 7u32;
        DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |_, _| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            Rgb([x as u8, (x >> 8) as u8, (x >> 16) as u8])
        }))
    }

    fn recebe(r: &mut Recebe, p: &[u8]) -> Option<Vec<u8>> {
        match le(p) {
            Some(Pacote::Parte {
                id,
                indice,
                total,
                dados,
            }) => r.parte(id, indice, total, dados),
            outro => panic!("{outro:?}"),
        }
    }

    #[test]
    fn miniatura_vai_e_volta_fora_de_ordem_e_repetida() {
        let jpeg = reduz(&ruido(1672, 941)).unwrap();
        let mut pacotes = partes(&jpeg);
        assert!(pacotes.len() > 5 && pacotes.len() <= MAX_PARTES);
        assert!(pacotes.iter().all(|p| crate::social::eh_extensao(p)));
        pacotes.reverse();
        let mut r = Recebe::default();
        let (ultimo, outros) = pacotes.split_last().unwrap();
        for p in outros.iter().chain(outros) {
            assert_eq!(recebe(&mut r, p), None);
        }
        assert_eq!(recebe(&mut r, ultimo).as_deref(), Some(&jpeg[..]));
        assert_eq!(abre(&jpeg).unwrap().dimensions(), (LARGURA, ALTURA));
    }

    #[test]
    fn partes_de_imagens_diferentes_ou_trocadas_nao_passam() {
        let a = partes(&reduz(&ruido(400, 300)).unwrap());
        let mut r = Recebe::default();
        for p in &a[..a.len() - 1] {
            recebe(&mut r, p);
        }
        // Começou outra imagem: o que havia da primeira é descartado.
        assert_eq!(r.parte(99, 0, 1, b"outra"), None);
        assert_eq!(recebe(&mut r, a.last().unwrap()), None);
        // Uma imagem interrompida no meio não atrapalha a seguinte.
        let nova = reduz(&DynamicImage::new_rgb8(640, 360)).unwrap();
        let b = partes(&nova);
        assert!(b.len() < a.len());
        let mut r = Recebe::default();
        for p in &a[1..] {
            recebe(&mut r, p);
        }
        let chegou = b.iter().filter_map(|p| recebe(&mut r, p)).next();
        assert_eq!(chegou.as_deref(), Some(&nova[..]));
        let mut estragada = a.clone();
        estragada[0][CAB + 50] ^= 1;
        let mut r = Recebe::default();
        assert!(estragada.iter().all(|p| recebe(&mut r, p).is_none()));
    }

    #[test]
    fn pacotes_invalidos_sao_recusados() {
        assert_eq!(le(&pede()), Some(Pacote::Pede));
        assert!(crate::social::eh_extensao(&pede()));
        let bom = partes(&reduz(&ruido(400, 300)).unwrap()).remove(0);
        assert!(le(&bom).is_some());
        let com = |pos: usize, v: u16| {
            let mut p = bom.clone();
            p[pos..pos + 2].copy_from_slice(&v.to_le_bytes());
            p
        };
        assert_eq!(le(&com(8, 900)), None, "índice além do total");
        assert_eq!(le(&com(10, 0)), None, "total zero");
        assert_eq!(le(&com(10, MAX_PARTES as u16 + 1)), None, "grande demais");
        assert_eq!(le(&bom[..bom.len() - 1]), None, "pedaço do meio cortado");
        assert_eq!(le(&bom[..CAB]), None, "sem dados");
        assert!(partes(&vec![0; MAX_JPEG + 1]).is_empty());
    }

    #[test]
    fn imagem_grande_ou_de_outro_formato_nao_abre() {
        let gera = |w, h, f| {
            let mut b = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(w, h).write_to(&mut b, f).unwrap();
            b.into_inner()
        };
        assert!(abre(&gera(LARGURA, ALTURA, ImageFormat::Jpeg)).is_some());
        assert!(abre(&gera(LARGURA + 1, ALTURA, ImageFormat::Jpeg)).is_none());
        assert!(abre(&gera(LARGURA, ALTURA + 1, ImageFormat::Jpeg)).is_none());
        assert!(abre(&gera(10, 10, ImageFormat::Png)).is_none());
        assert!(abre(b"nada disso").is_none());
    }

    #[test]
    fn le_o_arquivo_pelo_conteudo_e_nao_pela_extensao() {
        let nome = format!("silli-papel-{}.jpg", std::process::id());
        let arquivo = std::env::temp_dir().join(nome);
        ruido(900, 400)
            .save_with_format(&arquivo, ImageFormat::Png)
            .unwrap();
        let mini = abre(&miniatura(&arquivo).unwrap()).unwrap();
        assert_eq!(mini.dimensions(), (LARGURA, ALTURA));
        std::fs::write(&arquivo, b"nao e imagem").unwrap();
        assert!(miniatura(&arquivo).is_none());
        std::fs::remove_file(&arquivo).unwrap();
        assert!(miniatura(&arquivo).is_none());
    }

    #[test]
    fn so_responde_com_sessao_e_preserva_as_outras_mensagens() {
        let mut e = EstadoAnfitriao::default();
        let outra = crate::social::clipboard_ack(3);
        e.extensoes.extend([pede(), outra.clone(), pede()]);
        assert!(!tem_pedido(&mut e), "sem sessão");
        assert_eq!(e.extensoes, [outra]);
        e.em_sessao = Some(("10.0.0.1:1".parse().unwrap(), "x".into()));
        assert!(!tem_pedido(&mut e), "ninguém pediu");
        e.pede_papel = true;
        assert!(tem_pedido(&mut e));
        assert!(!tem_pedido(&mut e), "responde uma vez por pedido");
        e.extensoes.push_back(pede());
        assert!(tem_pedido(&mut e));
    }

    /// Confere neste PC: cargo test -p silli papel_deste_pc -- --ignored --nocapture
    #[test]
    #[ignore = "depende do papel de parede deste PC"]
    fn papel_deste_pc() {
        let arquivo = em_uso().expect("papel de parede");
        let inicio = Instant::now();
        let jpeg = miniatura(&arquivo).expect("miniatura");
        eprintln!(
            "{} → {} bytes em {:?}, {} partes",
            arquivo.display(),
            jpeg.len(),
            inicio.elapsed(),
            partes(&jpeg).len()
        );
        assert!(abre(&jpeg).is_some());
        if let Some(saida) = std::env::var_os("SILLI_TESTE_SAIDA") {
            std::fs::write(saida, jpeg).unwrap();
        }
    }
}
