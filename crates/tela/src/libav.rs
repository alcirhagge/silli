//! Decodificação direta pela libavcodec (DLLs do ffmpeg carregadas na hora de rodar).
//!
//! Por que não o ffmpeg.exe: como processo, ele separa os quadros com um "parser" e passa por filas
//! internas que seguravam 1–2 quadros (medido: 220 ms a 10 qps). Aqui cada quadro já chega inteiro
//! pelo transporte, vai direto pro decodificador e a imagem sai na mesma chamada.
//!
//! Só usamos o começo de AVFrame/AVPacket, que não muda há muitas versões (conferido nos cabeçalhos 8.1).

use crate::rtp::Codec;
use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};

#[repr(C)]
struct AVFrameInicio {
    data: [*mut u8; 8],
    linesize: [c_int; 8],
    extended_data: *mut *mut u8,
    width: c_int,
    height: c_int,
    nb_samples: c_int,
    format: c_int,
}

#[repr(C)]
struct AVPacketInicio {
    buf: *mut c_void,
    pts: i64,
    dts: i64,
    data: *mut u8,
    size: c_int,
    stream_index: c_int,
    flags: c_int,
}

const PADDING: usize = 64; // AV_INPUT_BUFFER_PADDING_SIZE
const EAGAIN: c_int = -11; // AVERROR(EAGAIN) no Windows

type FindDecoderByName = unsafe extern "C" fn(*const c_char) -> *const c_void;
type AllocContext3 = unsafe extern "C" fn(*const c_void) -> *mut c_void;
type Open2 = unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> c_int;
type SendPacket = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type ReceiveFrame = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type FreeContext = unsafe extern "C" fn(*mut *mut c_void);
type Alloc = unsafe extern "C" fn() -> *mut c_void;
type Free = unsafe extern "C" fn(*mut *mut c_void);
type Unref = unsafe extern "C" fn(*mut c_void);
type OptSet = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, c_int) -> c_int;
type GetPixFmt = unsafe extern "C" fn(*const c_char) -> c_int;
type SwsGetCached = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    *mut c_void,
    *mut c_void,
    *const f64,
) -> *mut c_void;
type SwsScale = unsafe extern "C" fn(
    *mut c_void,
    *const *const u8,
    *const c_int,
    c_int,
    c_int,
    *const *mut u8,
    *const c_int,
) -> c_int;
type SwsFree = unsafe extern "C" fn(*mut c_void);
type FindEncoderByName = unsafe extern "C" fn(*const c_char) -> *const c_void;
type SendFrame = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type ReceivePacket = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type FrameGetBuffer = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FrameMakeWritable = unsafe extern "C" fn(*mut c_void) -> c_int;
type FrameRef = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type HwDeviceCtxAlloc = unsafe extern "C" fn(c_int) -> *mut c_void;
type HwDeviceCtxInit = unsafe extern "C" fn(*mut c_void) -> c_int;
type HwFrameCtxAlloc = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type HwFrameCtxInit = unsafe extern "C" fn(*mut c_void) -> c_int;
type HwFrameGetBuffer = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int) -> c_int;
type BufferRef = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type BufferUnref = unsafe extern "C" fn(*mut *mut c_void);
type HwDeviceCtxCreate =
    unsafe extern "C" fn(*mut *mut c_void, c_int, *const c_char, *mut c_void, c_int) -> c_int;

pub struct Libav {
    find_decoder_by_name: FindDecoderByName,
    alloc_context3: AllocContext3,
    open2: Open2,
    send_packet: SendPacket,
    receive_frame: ReceiveFrame,
    free_context: FreeContext,
    packet_alloc: Alloc,
    packet_free: Free,
    frame_alloc: Alloc,
    frame_free: Free,
    frame_unref: Unref,
    frame_get_buffer: FrameGetBuffer,
    frame_make_writable: FrameMakeWritable,
    frame_ref: FrameRef,
    packet_unref: Unref,
    opt_set: OptSet,
    get_pix_fmt: GetPixFmt,
    sws_get_cached: SwsGetCached,
    sws_scale: SwsScale,
    sws_free: SwsFree,
    find_encoder_by_name: FindEncoderByName,
    send_frame: SendFrame,
    receive_packet: ReceivePacket,
    hw_device_ctx_alloc: HwDeviceCtxAlloc,
    hw_device_ctx_init: HwDeviceCtxInit,
    hw_frame_ctx_alloc: HwFrameCtxAlloc,
    hw_frame_ctx_init: HwFrameCtxInit,
    hw_frame_get_buffer: HwFrameGetBuffer,
    buffer_ref: BufferRef,
    buffer_unref: BufferUnref,
    hw_device_ctx_create: HwDeviceCtxCreate,
    pub pasta: PathBuf,
    _libs: Vec<Library>,
}

// Os ponteiros de função são só endereços nas DLLs, que ficam carregadas enquanto Libav existir.
unsafe impl Send for Libav {}
unsafe impl Sync for Libav {}

/// Onde procurar as DLLs: ao lado do programa, ou na pasta de ferramentas do projeto (desenvolvimento).
fn pastas_candidatas() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.to_path_buf());
            v.push(d.join("../../ferramentas/ffmpeg-shared/bin"));
        }
    }
    // Cargo coloca executáveis de teste em target/{debug,release}/deps.
    v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ferramentas/ffmpeg-shared/bin"));
    v
}

fn carrega_dll(pasta: &Path, nome: &str) -> Result<Library, String> {
    let p = pasta.join(nome);
    // LOAD_WITH_ALTERED_SEARCH_PATH: as dependências da DLL são procuradas na pasta DELA.
    unsafe { libloading::os::windows::Library::load_with_flags(&p, 0x0000_0008) }
        .map(Into::into)
        .map_err(|e| format!("{}: {e}", p.display()))
}

impl Libav {
    pub fn carrega() -> Result<Self, String> {
        let pasta = pastas_candidatas()
            .into_iter()
            .find(|d| d.join("avcodec-62.dll").exists())
            .ok_or("não achei avcodec-62.dll (as DLLs do ffmpeg precisam estar ao lado do silli-tela.exe)")?;
        let avutil = carrega_dll(&pasta, "avutil-60.dll")?;
        let swr = carrega_dll(&pasta, "swresample-6.dll")?;
        let avcodec = carrega_dll(&pasta, "avcodec-62.dll")?;
        let swscale = carrega_dll(&pasta, "swscale-9.dll")?;
        unsafe {
            macro_rules! f {
                ($lib:expr, $nome:literal) => {
                    *$lib
                        .get(concat!($nome, "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", $nome))?
                };
            }
            let l = Libav {
                find_decoder_by_name: f!(avcodec, "avcodec_find_decoder_by_name"),
                alloc_context3: f!(avcodec, "avcodec_alloc_context3"),
                open2: f!(avcodec, "avcodec_open2"),
                send_packet: f!(avcodec, "avcodec_send_packet"),
                receive_frame: f!(avcodec, "avcodec_receive_frame"),
                free_context: f!(avcodec, "avcodec_free_context"),
                packet_alloc: f!(avcodec, "av_packet_alloc"),
                packet_free: f!(avcodec, "av_packet_free"),
                frame_alloc: f!(avutil, "av_frame_alloc"),
                frame_free: f!(avutil, "av_frame_free"),
                frame_unref: f!(avutil, "av_frame_unref"),
                frame_get_buffer: f!(avutil, "av_frame_get_buffer"),
                frame_make_writable: f!(avutil, "av_frame_make_writable"),
                frame_ref: f!(avutil, "av_frame_ref"),
                packet_unref: f!(avcodec, "av_packet_unref"),
                opt_set: f!(avutil, "av_opt_set"),
                get_pix_fmt: f!(avutil, "av_get_pix_fmt"),
                sws_get_cached: f!(swscale, "sws_getCachedContext"),
                sws_scale: f!(swscale, "sws_scale"),
                sws_free: f!(swscale, "sws_freeContext"),
                find_encoder_by_name: f!(avcodec, "avcodec_find_encoder_by_name"),
                send_frame: f!(avcodec, "avcodec_send_frame"),
                receive_packet: f!(avcodec, "avcodec_receive_packet"),
                hw_device_ctx_alloc: f!(avutil, "av_hwdevice_ctx_alloc"),
                hw_device_ctx_init: f!(avutil, "av_hwdevice_ctx_init"),
                hw_frame_ctx_alloc: f!(avutil, "av_hwframe_ctx_alloc"),
                hw_frame_ctx_init: f!(avutil, "av_hwframe_ctx_init"),
                hw_frame_get_buffer: f!(avutil, "av_hwframe_get_buffer"),
                buffer_ref: f!(avutil, "av_buffer_ref"),
                buffer_unref: f!(avutil, "av_buffer_unref"),
                hw_device_ctx_create: f!(avutil, "av_hwdevice_ctx_create"),
                pasta,
                _libs: vec![swscale, avcodec, swr, avutil],
            };
            Ok(l)
        }
    }
}

pub struct Decodificador<'a> {
    lib: &'a Libav,
    ctx: *mut c_void,
    pkt: *mut c_void,
    quadro: *mut c_void,
    sws: *mut c_void,
    nv12_pix_fmt: c_int,
    d3d11_pix_fmt: c_int,
    hw_device_ref: *mut c_void,
    d3d_device: Option<ID3D11Device>,
    d3d_context: Option<ID3D11DeviceContext>,
    staging: Option<ID3D11Texture2D>,
    staging_size: (usize, usize),
    buf: Vec<u8>,
    /// Tamanho da imagem de origem do último quadro decodificado.
    pub origem: (usize, usize),
}

/// Filtro de escala: SILLI_SWS = area (padrão) | bicubic | bilinear | fast_bilinear.
/// Medido (1080p → 1800×1012, H.264 fatiado, threads automáticas): bicubic 12,3 ms · area 8,5 · bilinear 8,0.
/// "area" (média de área) é o melhor pra REDUZIR texto: nítido sem serrilhado, quase no custo do bilinear.
fn filtro_sws() -> (&'static str, c_int) {
    match std::env::var("SILLI_SWS").as_deref() {
        Ok("bicubic") => ("bicubic", 4),
        Ok("fast_bilinear") => ("fast_bilinear", 1),
        Ok("bilinear") => ("bilinear", 2),
        _ => ("area", 32),
    }
}

unsafe impl Send for Decodificador<'_> {}

/// Resultado de alimentar um quadro.
pub enum Saida {
    /// Decodificou, mas não converteu (quadro intermediário de um lote atrasado).
    SoDecodificou,
    /// Imagem pronta em `destino` no tamanho pedido.
    Imagem,
    /// O decodificador não devolveu imagem (ex.: quadro corrompido após perda).
    Nada,
}

impl<'a> Decodificador<'a> {
    /// Creates a decoder that returns NV12. D3D11VA is attempted first; software decode is the fallback.
    pub fn novo(lib: &'a Libav, codec: &str, forcar_cpu: bool) -> Result<Self, String> {
        unsafe {
            let nome = CString::new(codec).unwrap();
            let decoder = (lib.find_decoder_by_name)(nome.as_ptr());
            if decoder.is_null() {
                return Err(format!("decodificador {codec} nao existe nestas DLLs"));
            }
            let nv12 = (lib.get_pix_fmt)(CString::new("nv12").unwrap().as_ptr());
            let d3d11_pix_fmt = (lib.get_pix_fmt)(CString::new("d3d11").unwrap().as_ptr());
            if nv12 < 0 || d3d11_pix_fmt < 0 {
                return Err("NV12 ou D3D11 nao esta disponivel no FFmpeg".into());
            }
            let configurar = |ctx: *mut c_void| {
                let set = |k: &str, v: &str| {
                    let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                    (lib.opt_set)(ctx, k.as_ptr(), v.as_ptr(), 0)
                };
                let threads = std::env::var("SILLI_DEC_THREADS").unwrap_or_else(|_| "0".into());
                let _ = set("thread_type", "slice");
                let _ = set("threads", &threads);
                let _ = set("flags", "+low_delay");
            };
            let mut ctx = (lib.alloc_context3)(decoder);
            if ctx.is_null() {
                return Err(format!("nao alocou o contexto de {codec}"));
            }
            configurar(ctx);

            let mut hw_device_ref = std::ptr::null_mut();
            let mut d3d_device = None;
            let mut d3d_context = None;
            let mut candidato = std::ptr::null_mut();
            let forcar_cpu = forcar_cpu
                || std::env::var_os("SILLI_DECODER_CPU").is_some_and(|valor| valor == "1");
            let criado = if forcar_cpu {
                -1
            } else {
                (lib.hw_device_ctx_create)(
                    &mut candidato,
                    7,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                )
            };
            if criado >= 0 && !candidato.is_null() {
                let mut raw_device = std::ptr::null_mut();
                let mut raw_context = std::ptr::null_mut();
                silli_d3d11_device_handles(candidato, &mut raw_device, &mut raw_context);
                if !raw_device.is_null() && !raw_context.is_null() {
                    let para_codec = (lib.buffer_ref)(candidato);
                    if !para_codec.is_null() {
                        silli_avctx_use_d3d11_decoder(ctx, para_codec);
                        d3d_device = Some(ID3D11Device::from_raw(raw_device.cast()));
                        d3d_context = Some(ID3D11DeviceContext::from_raw(raw_context.cast()));
                        hw_device_ref = candidato;
                    } else {
                        drop(ID3D11Device::from_raw(raw_device.cast()));
                        drop(ID3D11DeviceContext::from_raw(raw_context.cast()));
                        let mut referencia = candidato;
                        (lib.buffer_unref)(&mut referencia);
                    }
                } else {
                    if !raw_device.is_null() {
                        drop(ID3D11Device::from_raw(raw_device.cast()));
                    }
                    if !raw_context.is_null() {
                        drop(ID3D11DeviceContext::from_raw(raw_context.cast()));
                    }
                    let mut referencia = candidato;
                    (lib.buffer_unref)(&mut referencia);
                }
            } else if !candidato.is_null() {
                let mut referencia = candidato;
                (lib.buffer_unref)(&mut referencia);
            }

            if (lib.open2)(ctx, decoder, std::ptr::null_mut()) < 0 {
                (lib.free_context)(&mut ctx);
                if !hw_device_ref.is_null() {
                    (lib.buffer_unref)(&mut hw_device_ref);
                    d3d_device = None;
                    d3d_context = None;
                    ctx = (lib.alloc_context3)(decoder);
                    if ctx.is_null() {
                        return Err(format!("nao reabriu o contexto de {codec} em CPU"));
                    }
                    configurar(ctx);
                    if (lib.open2)(ctx, decoder, std::ptr::null_mut()) < 0 {
                        (lib.free_context)(&mut ctx);
                        return Err(format!("nao abriu o decodificador {codec} em CPU"));
                    }
                } else {
                    return Err(format!("nao abriu o decodificador {codec}"));
                }
            }

            let mut pkt = (lib.packet_alloc)();
            let mut quadro = (lib.frame_alloc)();
            if pkt.is_null() || quadro.is_null() {
                (lib.packet_free)(&mut pkt);
                (lib.frame_free)(&mut quadro);
                (lib.free_context)(&mut ctx);
                if !hw_device_ref.is_null() {
                    (lib.buffer_unref)(&mut hw_device_ref);
                }
                return Err("nao alocou os quadros do decodificador".into());
            }
            Ok(Self {
                lib,
                ctx,
                pkt,
                quadro,
                sws: std::ptr::null_mut(),
                nv12_pix_fmt: nv12,
                d3d11_pix_fmt,
                hw_device_ref,
                d3d_device,
                d3d_context,
                staging: None,
                staging_size: (0, 0),
                buf: Vec::new(),
                origem: (0, 0),
            })
        }
    }

    pub fn usa_d3d11_va(&self) -> bool {
        !self.hw_device_ref.is_null()
    }

    /// Decodifica um quadro Annex B. Se `converter`, escreve NV12 em `destino`.
    fn staging_para(&mut self, width: usize, height: usize) -> Result<(), String> {
        if self.staging.is_some() && self.staging_size == (width, height) {
            return Ok(());
        }
        let device = self.d3d_device.as_ref().ok_or("device D3D11 ausente")?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width as u32,
            Height: height as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| e.to_string())?;
        }
        self.staging = Some(staging.ok_or("D3D11 nao criou staging NV12")?);
        self.staging_size = (width, height);
        Ok(())
    }

    fn copia_nv12_d3d11(
        &mut self,
        width: usize,
        height: usize,
        destino: &mut [u8],
    ) -> Result<(), String> {
        if width % 2 != 0 || height % 2 != 0 || destino.len() != width * height * 3 / 2 {
            return Err("dimensoes ou tamanho NV12 invalidos".into());
        }
        self.staging_para(width, height)?;
        let context = self.d3d_context.as_ref().ok_or("contexto D3D11 ausente")?;
        let staging = self.staging.as_ref().ok_or("staging D3D11 ausente")?;
        let r = unsafe {
            silli_d3d11_frame_copy_to_staging(
                context.as_raw() as *mut c_void,
                self.quadro,
                staging.as_raw() as *mut c_void,
                0,
                0,
                width as c_int,
                height as c_int,
            )
        };
        if r < 0 {
            return Err("textura D3D11 do decoder nao e NV12 compativel".into());
        }
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let resultado = (|| {
                let pitch = mapped.RowPitch as usize;
                if mapped.pData.is_null() || pitch < width {
                    return Err("mapa D3D11 NV12 invalido".to_string());
                }
                let src = mapped.pData as *const u8;
                let (y_plane, uv_plane) = destino.split_at_mut(width * height);
                for y in 0..height {
                    let row = std::slice::from_raw_parts(src.add(y * pitch), width);
                    y_plane[y * width..(y + 1) * width].copy_from_slice(row);
                }
                let uv_base = src.add(pitch * height);
                for y in 0..height / 2 {
                    let row = std::slice::from_raw_parts(uv_base.add(y * pitch), width);
                    uv_plane[y * width..(y + 1) * width].copy_from_slice(row);
                }
                Ok(())
            })();
            context.Unmap(staging, 0);
            resultado
        }
    }

    fn amostra_luma_d3d11(
        &mut self,
        x: usize,
        y: usize,
        amostras: &mut [u8; 32],
    ) -> Result<(), String> {
        self.staging_para(128, 64)?;
        let context = self.d3d_context.as_ref().ok_or("contexto D3D11 ausente")?;
        let staging = self.staging.as_ref().ok_or("staging D3D11 ausente")?;
        let r = unsafe {
            silli_d3d11_frame_copy_to_staging(
                context.as_raw() as *mut c_void,
                self.quadro,
                staging.as_raw() as *mut c_void,
                x as c_int,
                y as c_int,
                128,
                64,
            )
        };
        if r < 0 {
            return Err("textura D3D11 nao contem a regiao NV12 do codigo".into());
        }
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let resultado = (|| {
                let pitch = mapped.RowPitch as usize;
                if mapped.pData.is_null() || pitch < 128 {
                    return Err("mapa D3D11 NV12 invalido".to_string());
                }
                let src = mapped.pData as *const u8;
                for (i, amostra) in amostras.iter_mut().enumerate() {
                    let sx = (i % 8) * 16 + 8;
                    let sy = (i / 8) * 16 + 8;
                    *amostra = *src.add(sy * pitch + sx);
                }
                Ok(())
            })();
            context.Unmap(staging, 0);
            resultado
        }
    }

    /// Lê só os 32 pixels de luma do marcador, sem converter ou copiar o quadro inteiro.
    pub fn alimenta_luma(
        &mut self,
        dados: &[u8],
        x: usize,
        y: usize,
        amostras: &mut [u8; 32],
    ) -> Saida {
        unsafe {
            self.buf.clear();
            self.buf.extend_from_slice(dados);
            self.buf.resize(dados.len() + PADDING, 0);
            let p = self.pkt as *mut AVPacketInicio;
            (*p).data = self.buf.as_mut_ptr();
            (*p).size = dados.len() as c_int;
            let r = (self.lib.send_packet)(self.ctx, self.pkt);
            (*p).data = std::ptr::null_mut();
            (*p).size = 0;
            if r < 0 && r != EAGAIN {
                return Saida::Nada;
            }
            let mut saida = Saida::Nada;
            loop {
                if (self.lib.receive_frame)(self.ctx, self.quadro) < 0 {
                    break;
                }
                let f = &*(self.quadro as *const AVFrameInicio);
                self.origem = (f.width as usize, f.height as usize);
                let resultado = if f.format == self.d3d11_pix_fmt {
                    self.amostra_luma_d3d11(x, y, amostras)
                } else if f.width as usize >= x + 128
                    && f.height as usize >= y + 64
                    && !f.data[0].is_null()
                {
                    for (i, amostra) in amostras.iter_mut().enumerate() {
                        let sx = x + (i % 8) * 16 + 8;
                        let sy = y + (i / 8) * 16 + 8;
                        *amostra =
                            *f.data[0].offset(sy as isize * f.linesize[0] as isize + sx as isize);
                    }
                    Ok(())
                } else {
                    Err("quadro decodificado nao contem plano Y suficiente".into())
                };
                if resultado.is_ok() {
                    saida = Saida::Imagem;
                }
                (self.lib.frame_unref)(self.quadro);
            }
            saida
        }
    }

    pub fn alimenta(
        &mut self,
        dados: &[u8],
        converter: bool,
        destino: &mut [u8],
        lw: usize,
        lh: usize,
    ) -> Saida {
        unsafe {
            self.buf.clear();
            self.buf.extend_from_slice(dados);
            self.buf.resize(dados.len() + PADDING, 0);
            let p = self.pkt as *mut AVPacketInicio;
            (*p).data = self.buf.as_mut_ptr();
            (*p).size = dados.len() as c_int;
            // Pacote sem "buf": o decodificador copia os dados (precisa do padding zerado no fim).
            let r = (self.lib.send_packet)(self.ctx, self.pkt);
            (*p).data = std::ptr::null_mut();
            (*p).size = 0;
            if r < 0 && r != EAGAIN {
                return Saida::Nada;
            }
            let mut saida = Saida::Nada;
            loop {
                let r = (self.lib.receive_frame)(self.ctx, self.quadro);
                if r < 0 {
                    break;
                }
                let f = &*(self.quadro as *const AVFrameInicio);
                self.origem = (f.width as usize, f.height as usize);
                let cabe = destino.len() == lw * lh * 3 / 2;
                if converter && cabe && lw > 0 && lh > 0 && f.format == self.d3d11_pix_fmt {
                    match self.copia_nv12_d3d11(lw, lh, destino) {
                        Ok(()) => saida = Saida::Imagem,
                        Err(e) => eprintln!("D3D11 NV12 readback: {e}"),
                    }
                } else if converter && cabe && lw > 0 && lh > 0 {
                    let (_, flags) = filtro_sws();
                    self.sws = (self.lib.sws_get_cached)(
                        self.sws,
                        f.width,
                        f.height,
                        f.format,
                        lw as c_int,
                        lh as c_int,
                        self.nv12_pix_fmt,
                        flags,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    if !self.sws.is_null() {
                        let base = destino.as_mut_ptr();
                        let (dst, passo) = (
                            [
                                base,
                                base.add(lw * lh),
                                std::ptr::null_mut(),
                                std::ptr::null_mut(),
                            ],
                            [lw as c_int, lw as c_int, 0, 0],
                        );
                        let rows = (self.lib.sws_scale)(
                            self.sws,
                            f.data.as_ptr() as *const *const u8,
                            f.linesize.as_ptr(),
                            0,
                            f.height,
                            dst.as_ptr(),
                            passo.as_ptr(),
                        );
                        if rows == lh as c_int {
                            saida = Saida::Imagem;
                        }
                    }
                } else if !matches!(saida, Saida::Imagem) {
                    saida = Saida::SoDecodificou;
                }
                (self.lib.frame_unref)(self.quadro);
            }
            saida
        }
    }
}

impl Drop for Decodificador<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.sws.is_null() {
                (self.lib.sws_free)(self.sws);
            }
            (self.lib.frame_free)(&mut self.quadro);
            (self.lib.packet_free)(&mut self.pkt);
            (self.lib.free_context)(&mut self.ctx);
            if !self.hw_device_ref.is_null() {
                (self.lib.buffer_unref)(&mut self.hw_device_ref);
            }
        }
    }
}

extern "C" {
    fn silli_avctx_config(
        ctx: *mut c_void,
        width: c_int,
        height: c_int,
        pix_fmt: c_int,
        slices: c_int,
        bitrate: i64,
        max_rate: i64,
        buffer_size: c_int,
        framerate: c_int,
    );
    fn silli_frame_config(
        frame: *mut c_void,
        width: c_int,
        height: c_int,
        pix_fmt: c_int,
        pts: i64,
        picture_type: c_int,
    );
    fn silli_frame_planes(frame: *const c_void, data: *mut *mut u8, linesize: *mut c_int);
    fn silli_packet_data(packet: *const c_void, data: *mut *const u8, size: *mut c_int);
    fn silli_packet_is_key(packet: *const c_void) -> c_int;
    fn silli_d3d11_device_config(reference: *mut c_void, device: *mut c_void, context: *mut c_void);
    fn silli_d3d11_frames_config(
        reference: *mut c_void,
        format: c_int,
        sw_format: c_int,
        width: c_int,
        height: c_int,
        pool_size: c_int,
    );
    fn silli_d3d11_copy_frame(
        context: *mut c_void,
        frame: *mut c_void,
        source: *mut c_void,
        width: c_int,
        height: c_int,
    ) -> c_int;
    fn silli_avctx_hw_device_ctx(ctx: *mut c_void, device: *mut c_void);
    fn silli_avctx_hw_frames_ctx(ctx: *mut c_void, frames: *mut c_void);
    fn silli_avctx_use_d3d11_decoder(ctx: *mut c_void, device: *mut c_void);
    fn silli_d3d11_device_handles(
        reference: *mut c_void,
        device: *mut *mut c_void,
        context: *mut *mut c_void,
    );
    fn silli_d3d11_frame_copy_to_staging(
        context: *mut c_void,
        frame: *const c_void,
        staging: *mut c_void,
        source_x: c_int,
        source_y: c_int,
        width: c_int,
        height: c_int,
    ) -> c_int;
}

/// Encoder H.264 carregado da mesma libavcodec das DLLs do decodificador.
/// O quadro de entrada é BGRA da captura; x264/QSV/MF recebem NV12 por swscale.
pub struct Codificador<'a> {
    lib: &'a Libav,
    ctx: *mut c_void,
    frame: *mut c_void,
    last_gpu_frame: *mut c_void,
    packet: *mut c_void,
    sws: *mut c_void,
    width: usize,
    height: usize,
    pixel_fmt: c_int,
    bgra: bool,
    hw_device_ref: *mut c_void,
    hw_frames_ref: *mut c_void,
    d3d_context: Option<ID3D11DeviceContext>,
    pub gpu_d3d11: bool,
    pub nome: &'static str,
}

unsafe impl Send for Codificador<'_> {}

impl<'a> Codificador<'a> {
    pub fn novo(
        lib: &'a Libav,
        codec: Codec,
        encoder: &'static str,
        width: usize,
        height: usize,
        fps: u32,
        mbps: f64,
        slices: u32,
        d3d11: Option<(&ID3D11Device, &ID3D11DeviceContext)>,
    ) -> Result<Self, String> {
        unsafe {
            let gpu_d3d11 = matches!(encoder, "amf" | "nvenc") && d3d11.is_some();
            let (nome, formato, bgra) = match (codec, encoder) {
                (Codec::H264, "amf") => ("h264_amf", "bgra", true),
                (Codec::H264, "nvenc") => ("h264_nvenc", "bgra", true),
                (Codec::H264, "qsv") => ("h264_qsv", "nv12", false),
                (Codec::H264, "mf") => ("h264_mf", "nv12", false),
                (Codec::H264, "x264") => ("libx264", "nv12", false),
                (Codec::Hevc, "amf") => ("hevc_amf", "bgra", true),
                (Codec::Hevc, "nvenc") => ("hevc_nvenc", "bgra", true),
                (Codec::Hevc, "qsv") => ("hevc_qsv", "nv12", false),
                (Codec::Hevc, "mf") => ("hevc_mf", "nv12", false),
                (Codec::Hevc, "x264") => ("libx265", "nv12", false),
                _ => return Err(format!("encoder desconhecido: {encoder}")),
            };
            let nome_c = CString::new(nome).unwrap();
            let ptr_codec = (lib.find_encoder_by_name)(nome_c.as_ptr());
            if ptr_codec.is_null() {
                return Err(format!("{nome} não está disponível nesta libavcodec"));
            }
            let ctx = (lib.alloc_context3)(ptr_codec);
            if ctx.is_null() {
                return Err(format!("não alocou o contexto de {nome}"));
            }
            let formato = if gpu_d3d11 { "d3d11" } else { formato };
            let formato_c = CString::new(formato).unwrap();
            let pix_fmt = (lib.get_pix_fmt)(formato_c.as_ptr());
            if pix_fmt < 0 {
                let mut ctx = ctx;
                (lib.free_context)(&mut ctx);
                return Err(format!("pixel format {formato} não está disponível"));
            }
            silli_avctx_config(
                ctx,
                width as c_int,
                height as c_int,
                pix_fmt,
                slices as c_int,
                (mbps * 1_000_000.0) as i64,
                (mbps * 2_000_000.0) as i64,
                (mbps * 250_000.0).max(500_000.0) as c_int,
                fps as c_int,
            );
            let (hw_device_ref, hw_frames_ref, d3d_context) = if gpu_d3d11 {
                let (device, context) = d3d11.unwrap();
                let device_ref = (lib.hw_device_ctx_alloc)(7); // AV_HWDEVICE_TYPE_D3D11VA
                if device_ref.is_null() {
                    let mut ctx = ctx;
                    (lib.free_context)(&mut ctx);
                    return Err("nÃ£o alocou AVHWDeviceContext D3D11VA".into());
                }
                let device_owned = device.clone();
                let context_owned = context.clone();
                silli_d3d11_device_config(
                    device_ref,
                    device_owned.as_raw() as *mut c_void,
                    context_owned.as_raw() as *mut c_void,
                );
                std::mem::forget(device_owned);
                std::mem::forget(context_owned);
                if (lib.hw_device_ctx_init)(device_ref) < 0 {
                    let mut r = device_ref;
                    (lib.buffer_unref)(&mut r);
                    let mut ctx = ctx;
                    (lib.free_context)(&mut ctx);
                    return Err("nÃ£o inicializou AVHWDeviceContext D3D11VA".into());
                }
                let frames_ref = (lib.hw_frame_ctx_alloc)(device_ref);
                if frames_ref.is_null() {
                    let mut r = device_ref;
                    (lib.buffer_unref)(&mut r);
                    let mut ctx = ctx;
                    (lib.free_context)(&mut ctx);
                    return Err("nÃ£o alocou AVHWFramesContext D3D11".into());
                }
                let sw = (lib.get_pix_fmt)(CString::new("bgra").unwrap().as_ptr());
                silli_d3d11_frames_config(
                    frames_ref,
                    pix_fmt,
                    sw,
                    width as c_int,
                    height as c_int,
                    32,
                );
                if (lib.hw_frame_ctx_init)(frames_ref) < 0 {
                    let mut f = frames_ref;
                    (lib.buffer_unref)(&mut f);
                    let mut d = device_ref;
                    (lib.buffer_unref)(&mut d);
                    let mut ctx = ctx;
                    (lib.free_context)(&mut ctx);
                    return Err("nÃ£o inicializou pool de texturas D3D11".into());
                }
                let device_for_ctx = (lib.buffer_ref)(device_ref);
                let frames_for_ctx = (lib.buffer_ref)(frames_ref);
                if device_for_ctx.is_null() || frames_for_ctx.is_null() {
                    if !device_for_ctx.is_null() {
                        let mut r = device_for_ctx;
                        (lib.buffer_unref)(&mut r);
                    }
                    if !frames_for_ctx.is_null() {
                        let mut r = frames_for_ctx;
                        (lib.buffer_unref)(&mut r);
                    }
                    let mut f = frames_ref;
                    (lib.buffer_unref)(&mut f);
                    let mut d = device_ref;
                    (lib.buffer_unref)(&mut d);
                    let mut ctx = ctx;
                    (lib.free_context)(&mut ctx);
                    return Err("nÃ£o referenciou contexts D3D11".into());
                }
                silli_avctx_hw_device_ctx(ctx, device_for_ctx);
                silli_avctx_hw_frames_ctx(ctx, frames_for_ctx);
                (device_ref, frames_ref, Some(context.clone()))
            } else {
                (std::ptr::null_mut(), std::ptr::null_mut(), None)
            };
            let libera_hw = || {
                if !hw_frames_ref.is_null() {
                    let mut r = hw_frames_ref;
                    (lib.buffer_unref)(&mut r);
                }
                if !hw_device_ref.is_null() {
                    let mut r = hw_device_ref;
                    (lib.buffer_unref)(&mut r);
                }
            };
            let set = |chave: &str, valor: &str| {
                let (k, v) = (CString::new(chave).unwrap(), CString::new(valor).unwrap());
                (lib.opt_set)(ctx, k.as_ptr(), v.as_ptr(), 1) >= 0
            };
            match encoder {
                "amf" => {
                    for (k, v) in [
                        ("usage", "ultralowlatency"),
                        ("quality", "balanced"),
                        ("async_depth", "1"),
                        ("latency", "1"),
                        ("rc", "vbr_latency"),
                        ("qp_i", "20"),
                        ("qp_p", "24"),
                        ("forced_idr", "1"),
                    ] {
                        let _ = set(k, v);
                    }
                }
                "nvenc" => {
                    for (k, v) in [
                        ("preset", "p2"),
                        ("tune", "ull"),
                        ("rc", "vbr"),
                        ("delay", "0"),
                        ("zerolatency", "1"),
                        ("async_depth", "1"),
                        ("forced-idr", "1"),
                        ("max_qp", "24"),
                    ] {
                        let _ = set(k, v);
                    }
                }
                "qsv" => {
                    for (k, v) in [
                        ("preset", "veryfast"),
                        ("async_depth", "1"),
                        ("forced_idr", "1"),
                    ] {
                        let _ = set(k, v);
                    }
                }
                "mf" => {
                    for (k, v) in [
                        ("rate_control", "ld_vbr"),
                        ("scenario", "display_remoting"),
                        ("forced_idr", "1"),
                    ] {
                        let _ = set(k, v);
                    }
                }
                _ => {
                    let _ = set("preset", "ultrafast");
                    let _ = set("tune", "zerolatency");
                    let _ = set("forced-idr", "1");
                    let keyint = fps.saturating_mul(2).max(1);
                    if codec == Codec::Hevc {
                        let _ = set("x265-params", &format!("keyint={keyint}:min-keyint={keyint}:scenecut=0:repeat-headers=1:annexb=1"));
                    } else {
                        let _ = set("x264-params", &format!("keyint={keyint}:min-keyint={keyint}:scenecut=0:repeat-headers=1:annexb=1"));
                    }
                }
            }
            if (lib.open2)(ctx, ptr_codec, std::ptr::null_mut()) < 0 {
                let mut ctx = ctx;
                (lib.free_context)(&mut ctx);
                libera_hw();
                return Err(format!("não abriu o encoder {nome}"));
            }
            let frame = (lib.frame_alloc)();
            let last_gpu_frame = if gpu_d3d11 {
                (lib.frame_alloc)()
            } else {
                std::ptr::null_mut()
            };
            let packet = (lib.packet_alloc)();
            if frame.is_null() || packet.is_null() || (gpu_d3d11 && last_gpu_frame.is_null()) {
                let mut frame = frame;
                let mut last_gpu_frame = last_gpu_frame;
                let mut packet = packet;
                (lib.frame_free)(&mut frame);
                (lib.frame_free)(&mut last_gpu_frame);
                (lib.packet_free)(&mut packet);
                let mut ctx = ctx;
                (lib.free_context)(&mut ctx);
                libera_hw();
                return Err(format!("não alocou os buffers de {nome}"));
            }
            silli_frame_config(frame, width as c_int, height as c_int, pix_fmt, 0, 0);
            let r = if gpu_d3d11 {
                0
            } else {
                (lib.frame_get_buffer)(frame, 32)
            };
            if r < 0 {
                let mut frame = frame;
                let mut packet = packet;
                (lib.frame_free)(&mut frame);
                (lib.packet_free)(&mut packet);
                let mut ctx = ctx;
                (lib.free_context)(&mut ctx);
                libera_hw();
                return Err(format!("não alocou quadro de entrada para {nome} ({r})"));
            }
            Ok(Self {
                lib,
                ctx,
                frame,
                last_gpu_frame,
                packet,
                sws: std::ptr::null_mut(),
                width,
                height,
                pixel_fmt: pix_fmt,
                bgra,
                hw_device_ref,
                hw_frames_ref,
                d3d_context,
                gpu_d3d11,
                nome: encoder,
            })
        }
    }

    pub fn codifica(
        &mut self,
        bgra: &[u8],
        pts: i64,
        quadro_chave: bool,
    ) -> Result<(Vec<u8>, bool), String> {
        if self.gpu_d3d11 {
            return Err("encoder D3D11 exige uma textura da captura".into());
        }
        if bgra.len() < self.width * self.height * 4 {
            return Err("quadro BGRA menor que a resolução configurada".into());
        }
        unsafe {
            let r = (self.lib.frame_make_writable)(self.frame);
            if r < 0 {
                return Err(format!("AVFrame não ficou gravável ({r})"));
            }
            silli_frame_config(
                self.frame,
                self.width as c_int,
                self.height as c_int,
                self.pixel_fmt,
                pts,
                if quadro_chave { 1 } else { 0 },
            );
            let mut data = [std::ptr::null_mut(); 8];
            let mut linhas = [0; 8];
            silli_frame_planes(self.frame, data.as_mut_ptr(), linhas.as_mut_ptr());
            if data[0].is_null() || linhas[0] <= 0 {
                return Err("AVFrame sem plano de imagem".into());
            }
            if self.bgra {
                for y in 0..self.height {
                    std::ptr::copy_nonoverlapping(
                        bgra.as_ptr().add(y * self.width * 4),
                        data[0].add(y * linhas[0] as usize),
                        self.width * 4,
                    );
                }
            } else {
                self.sws = (self.lib.sws_get_cached)(
                    self.sws,
                    self.width as c_int,
                    self.height as c_int,
                    (self.lib.get_pix_fmt)(CString::new("bgra").unwrap().as_ptr()),
                    self.width as c_int,
                    self.height as c_int,
                    self.pixel_fmt,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if self.sws.is_null() {
                    return Err("não criou swscale BGRA→NV12".into());
                }
                let origem = [
                    bgra.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                ];
                let passos = [(self.width * 4) as c_int, 0, 0, 0];
                let linhas_convertidas = (self.lib.sws_scale)(
                    self.sws,
                    origem.as_ptr(),
                    passos.as_ptr(),
                    0,
                    self.height as c_int,
                    data.as_ptr(),
                    linhas.as_ptr(),
                );
                if linhas_convertidas != self.height as c_int {
                    return Err(format!(
                        "swscale converteu {linhas_convertidas}/{} linhas",
                        self.height
                    ));
                }
            }
            let r = (self.lib.send_frame)(self.ctx, self.frame);
            if r < 0 {
                return Err(format!("avcodec_send_frame falhou ({r})"));
            }
            let mut saida = Vec::new();
            let mut chave = false;
            loop {
                let r = (self.lib.receive_packet)(self.ctx, self.packet);
                if r == EAGAIN {
                    break;
                }
                if r < 0 {
                    return Err(format!("avcodec_receive_packet falhou ({r})"));
                }
                let mut ptr = std::ptr::null();
                let mut tamanho = 0;
                silli_packet_data(self.packet, &mut ptr, &mut tamanho);
                if tamanho > 0 && !ptr.is_null() {
                    saida.extend_from_slice(std::slice::from_raw_parts(ptr, tamanho as usize));
                    chave |= silli_packet_is_key(self.packet) != 0;
                }
                (self.lib.packet_unref)(self.packet);
            }
            Ok((saida, chave || quadro_chave))
        }
    }

    pub fn codifica_gpu(
        &mut self,
        source: &ID3D11Texture2D,
        pts: i64,
        quadro_chave: bool,
    ) -> Result<(Vec<u8>, bool), String> {
        if !self.gpu_d3d11 {
            return Err("encoder não foi configurado para D3D11".into());
        }
        unsafe {
            (self.lib.frame_unref)(self.frame);
            let r = (self.lib.hw_frame_get_buffer)(self.hw_frames_ref, self.frame, 0);
            if r < 0 {
                return Err(format!("av_hwframe_get_buffer falhou ({r})"));
            }
            silli_frame_config(
                self.frame,
                self.width as c_int,
                self.height as c_int,
                self.pixel_fmt,
                pts,
                if quadro_chave { 1 } else { 0 },
            );
            let context = self.d3d_context.as_ref().expect("contexto D3D11 ausente");
            let r = silli_d3d11_copy_frame(
                context.as_raw() as *mut c_void,
                self.frame,
                source.as_raw() as *mut c_void,
                self.width as c_int,
                self.height as c_int,
            );
            if r < 0 {
                (self.lib.frame_unref)(self.frame);
                return Err("texturas D3D11 da captura e do encoder não coincidem".into());
            }
            (self.lib.frame_unref)(self.last_gpu_frame);
            let r = (self.lib.frame_ref)(self.last_gpu_frame, self.frame);
            if r < 0 {
                (self.lib.frame_unref)(self.frame);
                return Err(format!("av_frame_ref D3D11 falhou ({r})"));
            }
            let r = (self.lib.send_frame)(self.ctx, self.frame);
            if r < 0 {
                (self.lib.frame_unref)(self.frame);
                return Err(format!("avcodec_send_frame D3D11 falhou ({r})"));
            }
            let mut saida = Vec::new();
            let mut chave = false;
            loop {
                let r = (self.lib.receive_packet)(self.ctx, self.packet);
                if r == EAGAIN {
                    break;
                }
                if r < 0 {
                    (self.lib.frame_unref)(self.frame);
                    return Err(format!("avcodec_receive_packet D3D11 falhou ({r})"));
                }
                let mut ptr = std::ptr::null();
                let mut tamanho = 0;
                silli_packet_data(self.packet, &mut ptr, &mut tamanho);
                if tamanho > 0 && !ptr.is_null() {
                    saida.extend_from_slice(std::slice::from_raw_parts(ptr, tamanho as usize));
                    chave |= silli_packet_is_key(self.packet) != 0;
                }
                (self.lib.packet_unref)(self.packet);
            }
            (self.lib.frame_unref)(self.frame);
            Ok((saida, chave || quadro_chave))
        }
    }

    pub fn codifica_gpu_repetido(&mut self, pts: i64) -> Result<(Vec<u8>, bool), String> {
        if !self.gpu_d3d11 || self.last_gpu_frame.is_null() {
            return Err("sem quadro D3D11 anterior para repetir".into());
        }
        unsafe {
            (self.lib.frame_unref)(self.frame);
            let r = (self.lib.frame_ref)(self.frame, self.last_gpu_frame);
            if r < 0 {
                return Err(format!(
                    "av_frame_ref do quadro D3D11 anterior falhou ({r})"
                ));
            }
            silli_frame_config(
                self.frame,
                self.width as c_int,
                self.height as c_int,
                self.pixel_fmt,
                pts,
                0,
            );
            let r = (self.lib.send_frame)(self.ctx, self.frame);
            if r < 0 {
                (self.lib.frame_unref)(self.frame);
                return Err(format!("avcodec_send_frame D3D11 repetido falhou ({r})"));
            }
            let mut saida = Vec::new();
            let mut chave = false;
            loop {
                let r = (self.lib.receive_packet)(self.ctx, self.packet);
                if r == EAGAIN {
                    break;
                }
                if r < 0 {
                    (self.lib.frame_unref)(self.frame);
                    return Err(format!(
                        "avcodec_receive_packet D3D11 repetido falhou ({r})"
                    ));
                }
                let mut ptr = std::ptr::null();
                let mut tamanho = 0;
                silli_packet_data(self.packet, &mut ptr, &mut tamanho);
                if tamanho > 0 && !ptr.is_null() {
                    saida.extend_from_slice(std::slice::from_raw_parts(ptr, tamanho as usize));
                    chave |= silli_packet_is_key(self.packet) != 0;
                }
                (self.lib.packet_unref)(self.packet);
            }
            (self.lib.frame_unref)(self.frame);
            Ok((saida, chave))
        }
    }
}

impl Drop for Codificador<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.sws.is_null() {
                (self.lib.sws_free)(self.sws);
            }
            (self.lib.frame_free)(&mut self.frame);
            (self.lib.frame_free)(&mut self.last_gpu_frame);
            (self.lib.packet_free)(&mut self.packet);
            (self.lib.free_context)(&mut self.ctx);
            if !self.hw_frames_ref.is_null() {
                (self.lib.buffer_unref)(&mut self.hw_frames_ref);
            }
            if !self.hw_device_ref.is_null() {
                (self.lib.buffer_unref)(&mut self.hw_device_ref);
            }
        }
    }
}
