//! H.264 sem FFmpeg: Media Foundation usa o encoder de hardware do Windows quando existe;
//! OpenH264, compilado no executável, funciona como alternativa por software.

pub use crate::libav::Saida;
use crate::libav::{Decodificador as LibavDecoder, Libav};
use crate::rtp::Codec;
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile,
    RateControlMode, SpsPpsStrategy, UsageType, VuiConfig,
};
use openh264::formats::{BgraSliceU8, YUVBuffer};
use openh264::Timestamp;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

pub struct CodecRuntime {
    libav: Libav,
}

impl CodecRuntime {
    pub fn carrega() -> Result<Self, String> {
        Ok(Self {
            libav: Libav::carrega()?,
        })
    }
}

pub struct Decodificador<'a> {
    decoder: LibavDecoder<'a>,
    pub origem: (usize, usize),
}

impl<'a> Decodificador<'a> {
    pub fn novo(runtime: &'a CodecRuntime, codec: Codec) -> Result<Self, String> {
        Self::novo_com_cpu(runtime, codec, false)
    }

    pub fn novo_com_cpu(
        runtime: &'a CodecRuntime,
        codec: Codec,
        forcar_cpu: bool,
    ) -> Result<Self, String> {
        let decoder = LibavDecoder::novo(&runtime.libav, codec.formato_ffmpeg(), forcar_cpu)?;
        Ok(Self {
            decoder,
            origem: (0, 0),
        })
    }

    pub fn usa_d3d11_va(&self) -> bool {
        self.decoder.usa_d3d11_va()
    }

    /// Amostra os centros dos 32 quadrados do marcador usando apenas o plano Y.
    pub fn alimenta_luma(
        &mut self,
        dados: &[u8],
        x: usize,
        y: usize,
        amostras: &mut [u8; 32],
    ) -> Saida {
        let saida = self.decoder.alimenta_luma(dados, x, y, amostras);
        self.origem = self.decoder.origem;
        saida
    }

    /// Decodifica um access unit H.264 e, quando solicitado, converte I420 para NV12.
    pub fn alimenta(
        &mut self,
        dados: &[u8],
        converter: bool,
        destino: &mut [u8],
        lw: usize,
        lh: usize,
    ) -> Saida {
        let saida = self.decoder.alimenta(dados, converter, destino, lw, lh);
        self.origem = self.decoder.origem;
        saida
    }
}

enum Backend {
    OpenH264(Encoder),
    #[cfg(target_os = "windows")]
    MediaFoundation(MediaFoundationEncoder),
}

pub struct Codificador<'a> {
    _runtime: &'a CodecRuntime,
    backend: Backend,
    width: usize,
    height: usize,
    pub gpu_d3d11: bool,
    pub nome: &'static str,
}

#[cfg(target_os = "windows")]
struct MediaFoundationEncoder {
    contexto: std::ptr::NonNull<std::ffi::c_void>,
}

#[cfg(target_os = "windows")]
impl MediaFoundationEncoder {
    fn novo(
        width: usize,
        height: usize,
        fps: u32,
        bitrate: u32,
        device: *mut std::ffi::c_void,
        context: *mut std::ffi::c_void,
    ) -> Result<Self, String> {
        use std::ffi::{c_char, c_void, CStr};
        use std::ptr::NonNull;

        unsafe extern "C" {
            fn silli_mf_encoder_create(
                width: u32,
                height: u32,
                fps: u32,
                bitrate: u32,
                device: *mut c_void,
                context: *mut c_void,
                output: *mut *mut c_void,
                error: *mut c_char,
                error_len: usize,
            ) -> i32;
        }

        let (width, height) = (
            u32::try_from(width).map_err(|_| "largura fora do limite do Media Foundation")?,
            u32::try_from(height).map_err(|_| "altura fora do limite do Media Foundation")?,
        );
        let mut contexto = std::ptr::null_mut();
        let mut erro = [0i8; 512];
        let resultado = unsafe {
            silli_mf_encoder_create(
                width,
                height,
                fps.max(1),
                bitrate,
                device,
                context,
                &mut contexto,
                erro.as_mut_ptr(),
                erro.len(),
            )
        };
        if resultado != 0 {
            let detalhe = unsafe { CStr::from_ptr(erro.as_ptr()) }.to_string_lossy();
            return Err(format!(
                "não iniciou o encoder de hardware do Media Foundation: {detalhe}"
            ));
        }
        let contexto = NonNull::new(contexto)
            .ok_or_else(|| "Media Foundation retornou um encoder vazio".to_string())?;
        Ok(Self { contexto })
    }

    fn usa_d3d11(&self) -> bool {
        use std::ffi::c_void;
        unsafe extern "C" {
            fn silli_mf_encoder_uses_d3d(context: *mut c_void) -> i32;
        }
        unsafe { silli_mf_encoder_uses_d3d(self.contexto.as_ptr()) != 0 }
    }

    fn codifica(&mut self, bgra: &[u8], pts: i64, chave: bool) -> Result<Vec<u8>, String> {
        use std::ffi::{c_char, c_void, CStr};
        use std::slice;

        unsafe extern "C" {
            fn silli_mf_encoder_encode(
                context: *mut c_void,
                bgra: *const u8,
                length: usize,
                pts_100us: i64,
                force_key: i32,
                output: *mut *const u8,
                output_len: *mut usize,
                error: *mut c_char,
                error_len: usize,
            ) -> i32;
        }

        let mut dados = std::ptr::null();
        let mut tamanho = 0usize;
        let mut erro = [0i8; 512];
        let resultado = unsafe {
            silli_mf_encoder_encode(
                self.contexto.as_ptr(),
                bgra.as_ptr(),
                bgra.len(),
                pts.max(0),
                i32::from(chave),
                &mut dados,
                &mut tamanho,
                erro.as_mut_ptr(),
                erro.len(),
            )
        };
        if resultado != 0 {
            let detalhe = unsafe { CStr::from_ptr(erro.as_ptr()) }.to_string_lossy();
            return Err(format!("Media Foundation: {detalhe}"));
        }
        if dados.is_null() || tamanho == 0 {
            return Err("Media Foundation retornou um quadro vazio".into());
        }
        Ok(unsafe { slice::from_raw_parts(dados, tamanho) }.to_vec())
    }

    fn codifica_textura(
        &mut self,
        textura: &ID3D11Texture2D,
        pts: i64,
        chave: bool,
    ) -> Result<Vec<u8>, String> {
        use std::ffi::{c_char, c_void, CStr};
        use std::slice;

        unsafe extern "C" {
            fn silli_mf_encoder_encode_texture(
                context: *mut c_void,
                texture: *mut c_void,
                pts_100us: i64,
                force_key: i32,
                output: *mut *const u8,
                output_len: *mut usize,
                error: *mut c_char,
                error_len: usize,
            ) -> i32;
        }

        let mut dados = std::ptr::null();
        let mut tamanho = 0usize;
        let mut erro = [0i8; 512];
        let resultado = unsafe {
            silli_mf_encoder_encode_texture(
                self.contexto.as_ptr(),
                textura.as_raw(),
                pts.max(0),
                i32::from(chave),
                &mut dados,
                &mut tamanho,
                erro.as_mut_ptr(),
                erro.len(),
            )
        };
        if resultado != 0 {
            let detalhe = unsafe { CStr::from_ptr(erro.as_ptr()) }.to_string_lossy();
            return Err(format!("Media Foundation D3D11: {detalhe}"));
        }
        if dados.is_null() || tamanho == 0 {
            return Err("Media Foundation retornou um quadro vazio".into());
        }
        Ok(unsafe { slice::from_raw_parts(dados, tamanho) }.to_vec())
    }

    fn codifica_repetido(&mut self, pts: i64, chave: bool) -> Result<Vec<u8>, String> {
        use std::ffi::{c_char, c_void, CStr};
        use std::slice;

        unsafe extern "C" {
            fn silli_mf_encoder_repeat_texture(
                context: *mut c_void,
                pts_100us: i64,
                force_key: i32,
                output: *mut *const u8,
                output_len: *mut usize,
                error: *mut c_char,
                error_len: usize,
            ) -> i32;
        }

        let mut dados = std::ptr::null();
        let mut tamanho = 0usize;
        let mut erro = [0i8; 512];
        let resultado = unsafe {
            silli_mf_encoder_repeat_texture(
                self.contexto.as_ptr(),
                pts.max(0),
                i32::from(chave),
                &mut dados,
                &mut tamanho,
                erro.as_mut_ptr(),
                erro.len(),
            )
        };
        if resultado != 0 {
            let detalhe = unsafe { CStr::from_ptr(erro.as_ptr()) }.to_string_lossy();
            return Err(format!("Media Foundation D3D11: {detalhe}"));
        }
        if dados.is_null() || tamanho == 0 {
            return Err("Media Foundation retornou um quadro vazio".into());
        }
        Ok(unsafe { slice::from_raw_parts(dados, tamanho) }.to_vec())
    }
}

#[cfg(target_os = "windows")]
impl Drop for MediaFoundationEncoder {
    fn drop(&mut self) {
        use std::ffi::c_void;
        unsafe extern "C" {
            fn silli_mf_encoder_destroy(context: *mut c_void);
        }
        unsafe { silli_mf_encoder_destroy(self.contexto.as_ptr()) };
    }
}

impl<'a> Codificador<'a> {
    pub fn novo(
        runtime: &'a CodecRuntime,
        codec: Codec,
        encoder: &'static str,
        width: usize,
        height: usize,
        fps: u32,
        mbps: f64,
        _slices: u32,
        _d3d11: Option<(
            &windows::Win32::Graphics::Direct3D11::ID3D11Device,
            &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
        )>,
    ) -> Result<Self, String> {
        if codec != Codec::H264 {
            return Err("os encoders embutidos aceitam H.264; HEVC não está disponível".into());
        }
        if width % 2 != 0 || height % 2 != 0 {
            return Err("o H.264 exige largura e altura pares".into());
        }
        let bitrate = (mbps * 1_000_000.0).clamp(100_000.0, u32::MAX as f64) as u32;
        let (backend, nome, gpu_d3d11) = match encoder {
            #[cfg(target_os = "windows")]
            "mf-d3d11" | "mf" => {
                let (device, context) = if encoder == "mf-d3d11" {
                    _d3d11
                        .map(|(device, context)| (device.as_raw(), context.as_raw()))
                        .unwrap_or((std::ptr::null_mut(), std::ptr::null_mut()))
                } else {
                    (std::ptr::null_mut(), std::ptr::null_mut())
                };
                let backend =
                    MediaFoundationEncoder::novo(width, height, fps, bitrate, device, context)?;
                let usa_gpu = encoder == "mf-d3d11" && backend.usa_d3d11();
                (Backend::MediaFoundation(backend), "mf", usa_gpu)
            }
            "openh264" => {
                let config = EncoderConfig::new()
                    .bitrate(BitRate::from_bps(bitrate))
                    .max_frame_rate(FrameRate::from_hz(fps.max(1) as f32))
                    .usage_type(UsageType::ScreenContentRealTime)
                    .rate_control_mode(RateControlMode::Bitrate)
                    .skip_frames(true)
                    .complexity(Complexity::Low)
                    .adaptive_quantization(false)
                    .background_detection(false)
                    .profile(Profile::Baseline)
                    .num_threads(0)
                    .sps_pps_strategy(SpsPpsStrategy::ConstantId)
                    .intra_frame_period(IntraFramePeriod::from_num_frames(
                        fps.saturating_mul(2).max(1),
                    ))
                    .vui(VuiConfig::bt709());
                let encoder =
                    Encoder::with_api_config(openh264::OpenH264API::from_source(), config)
                        .map_err(|e| format!("não iniciou o encoder H.264 embutido: {e}"))?;
                (Backend::OpenH264(encoder), "openh264", false)
            }
            _ => return Err("--encoder aceita auto, mf ou openh264".into()),
        };
        Ok(Self {
            _runtime: runtime,
            backend,
            width,
            height,
            gpu_d3d11,
            nome,
        })
    }

    pub fn codifica(
        &mut self,
        bgra: &[u8],
        pts: i64,
        quadro_chave: bool,
    ) -> Result<(Vec<u8>, bool), String> {
        let bytes = self.width * self.height * 4;
        if bgra.len() < bytes {
            return Err("quadro BGRA menor que a resolução configurada".into());
        }
        match &mut self.backend {
            Backend::OpenH264(encoder) => {
                if quadro_chave {
                    encoder.force_intra_frame();
                }
                let source = BgraSliceU8::new(&bgra[..bytes], (self.width, self.height));
                let yuv = YUVBuffer::from_rgb_source(source);
                let timestamp = Timestamp::from_millis((pts.max(0) / 10) as u64);
                let bitstream = encoder
                    .encode_at(&yuv, timestamp)
                    .map_err(|e| e.to_string())?;
                Ok((bitstream.to_vec(), quadro_chave))
            }
            #[cfg(target_os = "windows")]
            Backend::MediaFoundation(encoder) => Ok((
                encoder.codifica(&bgra[..bytes], pts, quadro_chave)?,
                quadro_chave,
            )),
        }
    }

    pub fn codifica_gpu(
        &mut self,
        _source: &ID3D11Texture2D,
        _pts: i64,
        _quadro_chave: bool,
    ) -> Result<(Vec<u8>, bool), String> {
        match &mut self.backend {
            #[cfg(target_os = "windows")]
            Backend::MediaFoundation(encoder) => Ok((
                encoder.codifica_textura(_source, _pts, _quadro_chave)?,
                _quadro_chave,
            )),
            Backend::OpenH264(_) => Err("OpenH264 recebe quadros BGRA da captura".into()),
        }
    }

    pub fn codifica_gpu_repetido(
        &mut self,
        _pts: i64,
        _quadro_chave: bool,
    ) -> Result<(Vec<u8>, bool), String> {
        match &mut self.backend {
            #[cfg(target_os = "windows")]
            Backend::MediaFoundation(encoder) => Ok((
                encoder.codifica_repetido(_pts, _quadro_chave)?,
                _quadro_chave,
            )),
            Backend::OpenH264(_) => Err("OpenH264 não repete texturas D3D11".into()),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::quadro::{embala, CabQuadro};

    #[test]
    fn encoder_decoder_h264_embutidos_fazem_ida_e_volta_nv12() {
        let runtime = CodecRuntime::carrega().unwrap();
        let (width, height) = (64, 64);
        let mut encoder = Codificador::novo(
            &runtime,
            Codec::H264,
            "openh264",
            width,
            height,
            30,
            1.0,
            1,
            None,
        )
        .unwrap();
        let mut bgra = vec![0u8; width * height * 4];
        for (i, px) in bgra.chunks_exact_mut(4).enumerate() {
            px[0] = (i % width) as u8;
            px[1] = (i / width) as u8;
            px[2] = 180;
            px[3] = 255;
        }
        let (bits, chave) = encoder.codifica(&bgra, 10_000, true).unwrap();
        assert!(chave);
        assert!(!bits.is_empty());
        let mut decoder = Decodificador::novo(&runtime, Codec::H264).unwrap();
        let cab = CabQuadro {
            codec: Codec::H264,
            chave,
            largura: width as u16,
            altura: height as u16,
            monitor: 0,
            monitores: 1,
        };
        let packet = embala(cab, &bits);
        let (_, payload) = crate::quadro::desembala(&packet).unwrap();
        let mut nv12 = vec![0u8; width * height * 3 / 2];
        assert!(matches!(
            decoder.alimenta(payload, true, &mut nv12, width, height),
            Saida::Imagem
        ));
        assert!(nv12.iter().any(|&v| v != 0));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn media_foundation_hardware_cifra_quadro_decodificavel() {
        let runtime = CodecRuntime::carrega().unwrap();
        let (width, height) = (320, 180);
        let Ok(mut encoder) =
            Codificador::novo(&runtime, Codec::H264, "mf", width, height, 30, 3.0, 1, None)
        else {
            eprintln!("pulando teste MF: não há encoder de hardware compatível neste PC");
            return;
        };
        let mut bgra = vec![0u8; width * height * 4];
        for (i, px) in bgra.chunks_exact_mut(4).enumerate() {
            px[0] = (i % width) as u8;
            px[1] = (i / width) as u8;
            px[2] = 180;
            px[3] = 255;
        }
        let (bits, chave) = encoder.codifica(&bgra, 10_000, true).unwrap();
        assert!(chave);
        assert!(!bits.is_empty());
        let mut decoder = Decodificador::novo(&runtime, Codec::H264).unwrap();
        let cab = CabQuadro {
            codec: Codec::H264,
            chave,
            largura: width as u16,
            altura: height as u16,
            monitor: 0,
            monitores: 1,
        };
        let packet = embala(cab, &bits);
        let (_, payload) = crate::quadro::desembala(&packet).unwrap();
        let mut nv12 = vec![0u8; width * height * 3 / 2];
        assert!(matches!(
            decoder.alimenta(payload, true, &mut nv12, width, height),
            Saida::Imagem
        ));
        assert!(nv12.iter().any(|&v| v != 0));
    }

    /// Mede quanto cada qualidade gasta de verdade: imagem cheia de detalhes rolando sem parar.
    /// Rodar com: cargo test --release -p silli mede_as_qualidades -- --ignored --nocapture
    #[test]
    #[ignore = "medição: usa o codificador de vídeo deste PC por uns 17 s"]
    fn mede_as_qualidades() {
        use std::time::{Duration, Instant};
        let runtime = CodecRuntime::carrega().unwrap();
        let (w, h) = (1920usize, 1080usize);
        // Blocos e "letras" com alguma repetição, como uma página rolando.
        let mut fonte = vec![0u8; w * h * 2 * 4];
        let mut x = 1u32;
        for (i, px) in fonte.chunks_exact_mut(4).enumerate() {
            let (col, lin) = (i % w, i / w);
            if col % 3 == 0 {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
            }
            let letra = lin % 18 < 11 && (col / 200) % 3 != 0 && x % 3 == 0;
            let fundo = 200 + ((lin / 120 + col / 320) % 4 * 15) as u8;
            let v = if letra { 20 } else { fundo };
            px.copy_from_slice(&[v, v, v.saturating_add(8), 255]);
        }
        // O reserva por software (openh264) não acompanha 1080p ao vivo: não entra na medição.
        for nome in ["mf"] {
            let mut medidas = Vec::new();
            for n in &crate::qualidade::NIVEIS {
                let Ok(mut enc) =
                    Codificador::novo(&runtime, Codec::H264, nome, w, h, n.fps, n.mbps, 6, None)
                else {
                    eprintln!("{nome}: indisponível neste PC");
                    break;
                };
                let (inicio, total) = (Instant::now(), n.fps * 4);
                let (mut bytes, mut maior_chave) = (0usize, 0usize);
                for q in 0..total {
                    let pts = 10_000 + i64::from(q) * 10_000 / i64::from(n.fps);
                    let chave = q % (n.fps * 2) == 0;
                    let topo = (q as usize * 600 / n.fps as usize) % h * w * 4;
                    let (b, _) = enc
                        .codifica(&fonte[topo..topo + w * h * 4], pts, chave)
                        .unwrap();
                    bytes += b.len();
                    if chave {
                        maior_chave = maior_chave.max(b.len());
                    }
                    let alvo = Duration::from_secs_f64(f64::from(q + 1) / f64::from(n.fps));
                    std::thread::sleep(alvo.saturating_sub(inicio.elapsed()));
                }
                let mbps = bytes as f64 * 8.0 / 4.0 / 1e6;
                eprintln!(
                    "{nome} {}: pedido {} Mbps a {} qps, saiu {mbps:.1} Mbps em {:.1} s, maior quadro-chave {} KB",
                    n.nome, n.mbps, n.fps, inicio.elapsed().as_secs_f64(), maior_chave / 1000
                );
                medidas.push(mbps);
            }
            assert!(
                medidas.windows(2).all(|m| m[1] < m[0]),
                "{nome}: {medidas:?}"
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn media_foundation_usa_textura_dxgi_sem_volta_pela_cpu() {
        use std::io;
        use std::time::Instant;

        let Ok(mut captura) = crate::captura_dxgi::Capturador::novo(0) else {
            eprintln!("pulando teste D3D11: não há saída DXGI para capturar");
            return;
        };
        let Some(ret) = crate::win::monitor_da_saida(0) else {
            eprintln!("pulando teste D3D11: o monitor 0 não está disponível");
            return;
        };
        let (width, height) = (ret.w as usize, ret.h as usize);
        let device = captura.device();
        let contexto = captura.contexto();
        let runtime = CodecRuntime::carrega().unwrap();
        let Ok(mut encoder) = Codificador::novo(
            &runtime,
            Codec::H264,
            "mf-d3d11",
            width,
            height,
            60,
            20.0,
            6,
            Some((&device, &contexto)),
        ) else {
            eprintln!("pulando teste D3D11: não há MFT H.264 compatível neste dispositivo");
            return;
        };
        if !encoder.gpu_d3d11 {
            eprintln!("pulando teste D3D11: o MFT disponível não aceita superfícies D3D11");
            return;
        }

        let inicio = Instant::now();
        let first = captura
            .proximo_com(2_000, |textura, pts| {
                encoder
                    .codifica_gpu(textura, pts, true)
                    .map_err(io::Error::other)
            })
            .unwrap()
            .expect("captura DXGI devolveu quadro");
        let primeiro_ms = inicio.elapsed().as_secs_f64() * 1000.0;
        assert!(!first.0.is_empty());

        let mut decoder = Decodificador::novo(&runtime, Codec::H264).unwrap();
        let cab = CabQuadro {
            codec: Codec::H264,
            chave: first.1,
            largura: width as u16,
            altura: height as u16,
            monitor: 0,
            monitores: 1,
        };
        let packet = embala(cab, &first.0);
        let (_, payload) = crate::quadro::desembala(&packet).unwrap();
        let mut nv12 = vec![0u8; width * height * 3 / 2];
        assert!(matches!(
            decoder.alimenta(payload, true, &mut nv12, width, height),
            Saida::Imagem
        ));
        assert!(nv12.iter().any(|&v| v != 0));

        let mut tempos = Vec::with_capacity(30);
        for i in 0..30 {
            let inicio = Instant::now();
            let pts = crate::captura_dxgi::qpc_100us() + i * 167;
            let (dados, chave) = encoder.codifica_gpu_repetido(pts, false).unwrap();
            tempos.push(inicio.elapsed().as_micros() as u64);
            assert!(!dados.is_empty());
            let cab = CabQuadro {
                codec: Codec::H264,
                chave,
                largura: width as u16,
                altura: height as u16,
                monitor: 0,
                monitores: 1,
            };
            let packet = embala(cab, &dados);
            let (_, payload) = crate::quadro::desembala(&packet).unwrap();
            assert!(matches!(
                decoder.alimenta(payload, true, &mut nv12, width, height),
                Saida::Imagem
            ));
        }
        tempos.sort_unstable();
        let p50 = tempos[tempos.len() / 2] as f64 / 1000.0;
        let p95 = tempos[(tempos.len() * 95 / 100).min(tempos.len() - 1)] as f64 / 1000.0;
        eprintln!(
            "Media Foundation D3D11 {}x{}: primeiro={:.1}ms, encode p50/p95={:.1}/{:.1}ms",
            width, height, primeiro_ms, p50, p95
        );
    }
}
