//! Decodificação direta pela libavcodec (DLLs do ffmpeg carregadas na hora de rodar).
//!
//! Por que não o ffmpeg.exe: como processo, ele separa os quadros com um "parser" e passa por filas
//! internas que seguravam 1–2 quadros (medido: 220 ms a 10 qps). Aqui cada quadro já chega inteiro
//! pelo transporte, vai direto pro decodificador e a imagem sai na mesma chamada.
//!
//! Só usamos o começo de AVFrame/AVPacket, que não muda há muitas versões (conferido nos cabeçalhos 8.1).

use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};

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
type SwsGetCached = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int, c_int, c_int, *mut c_void, *mut c_void, *const f64) -> *mut c_void;
type SwsScale = unsafe extern "C" fn(*mut c_void, *const *const u8, *const c_int, c_int, c_int, *const *mut u8, *const c_int) -> c_int;
type SwsFree = unsafe extern "C" fn(*mut c_void);
type SwsAlloc = unsafe extern "C" fn() -> *mut c_void;
type SwsScaleFrame = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> c_int;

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
    opt_set: OptSet,
    get_pix_fmt: GetPixFmt,
    sws_get_cached: SwsGetCached,
    sws_scale: SwsScale,
    sws_free: SwsFree,
    /// API nova do swscale (8.x): configura pelo próprio quadro e usa várias threads.
    sws_alloc: Option<SwsAlloc>,
    sws_scale_frame: Option<SwsScaleFrame>,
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
                    *$lib.get(concat!($nome, "\0").as_bytes()).map_err(|e| format!("{}: {e}", $nome))?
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
                opt_set: f!(avutil, "av_opt_set"),
                get_pix_fmt: f!(avutil, "av_get_pix_fmt"),
                sws_get_cached: f!(swscale, "sws_getCachedContext"),
                sws_scale: f!(swscale, "sws_scale"),
                sws_free: f!(swscale, "sws_freeContext"),
                sws_alloc: swscale.get(b"sws_alloc_context\0").ok().map(|s| *s),
                sws_scale_frame: swscale.get(b"sws_scale_frame\0").ok().map(|s| *s),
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
    /// Contexto do modo novo (dinâmico, com threads) e o quadro de destino que aponta pro nosso buffer.
    sws_novo: *mut c_void,
    destino_q: *mut c_void,
    bgra: c_int,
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
    /// `formato_saida`: nome do formato de pixel da imagem final ("rgba" pra placa de vídeo, "bgra"…).
    pub fn novo(lib: &'a Libav, codec: &str, formato_saida: &str) -> Result<Self, String> {
        unsafe {
            let nome = CString::new(codec).unwrap();
            let c = (lib.find_decoder_by_name)(nome.as_ptr());
            if c.is_null() {
                return Err(format!("decodificador {codec} não existe nestas DLLs"));
            }
            let ctx = (lib.alloc_context3)(c);
            let s = |k: &str, v: &str| {
                let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                (lib.opt_set)(ctx, k.as_ptr(), v.as_ptr(), 0)
            };
            // Sem threads de QUADRO (elas seguram quadros por definição). Threads de FATIA (slice) não
            // seguram nada: dividem o mesmo quadro entre núcleos, se o encoder fatiou.
            let threads = std::env::var("SILLI_DEC_THREADS").unwrap_or_else(|_| "0".into());
            s("thread_type", "slice");
            s("threads", &threads);
            s("flags", "+low_delay");
            if (lib.open2)(ctx, c, std::ptr::null_mut()) < 0 {
                let mut ctx = ctx;
                (lib.free_context)(&mut ctx);
                return Err(format!("não abriu o decodificador {codec}"));
            }
            let fmt = CString::new(formato_saida).unwrap();
            let bgra = (lib.get_pix_fmt)(fmt.as_ptr());
            // Modo novo do swscale com threads (SILLI_SWS_THREADS: 0 = automático; "legado" = desliga).
            let mut sws_novo = std::ptr::null_mut();
            let mut destino_q = std::ptr::null_mut();
            let threads = std::env::var("SILLI_SWS_THREADS").unwrap_or_else(|_| "0".into());
            if let (Some(alloc), Some(_), false) = (lib.sws_alloc, lib.sws_scale_frame, threads == "legado") {
                sws_novo = alloc();
                if !sws_novo.is_null() {
                    let (nome_filtro, _) = filtro_sws();
                    let s = |k: &str, v: &str| {
                        let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                        (lib.opt_set)(sws_novo, k.as_ptr(), v.as_ptr(), 0)
                    };
                    s("sws_flags", nome_filtro);
                    s("threads", &threads);
                    destino_q = (lib.frame_alloc)();
                }
            }
            Ok(Self {
                lib,
                ctx,
                pkt: (lib.packet_alloc)(),
                quadro: (lib.frame_alloc)(),
                sws: std::ptr::null_mut(),
                sws_novo,
                destino_q,
                bgra,
                buf: Vec::new(),
                origem: (0, 0),
            })
        }
    }

    /// Decodifica um quadro (Annex B inteiro). Se `converter`, escreve a imagem (4 bytes/pixel) em
    /// `destino`, que precisa ter exatamente `lw*lh*4` bytes — escala e cor numa passada só.
    pub fn alimenta(&mut self, dados: &[u8], converter: bool, destino: &mut [u8], lw: usize, lh: usize) -> Saida {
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
                let cabe = destino.len() == lw * lh * 4;
                if converter && cabe && lw > 0 && lh > 0 && !self.sws_novo.is_null() {
                    // Modo novo: o quadro de destino aponta direto pro nosso buffer (nada de cópia extra).
                    let d = &mut *(self.destino_q as *mut AVFrameInicio);
                    d.data = [std::ptr::null_mut(); 8];
                    d.linesize = [0; 8];
                    d.data[0] = destino.as_mut_ptr() as *mut u8;
                    d.linesize[0] = (lw * 4) as c_int;
                    d.width = lw as c_int;
                    d.height = lh as c_int;
                    d.format = self.bgra;
                    let meu = destino.as_mut_ptr() as *mut u8;
                    if (self.lib.sws_scale_frame.unwrap())(self.sws_novo, self.destino_q, self.quadro) >= 0 {
                        let d = &*(self.destino_q as *const AVFrameInicio);
                        if d.data[0] != meu && !d.data[0].is_null() {
                            // O swscale preferiu o buffer dele: copia linha a linha pro nosso.
                            let dst = std::slice::from_raw_parts_mut(meu, lw * lh * 4);
                            for y in 0..lh {
                                let src = std::slice::from_raw_parts(d.data[0].add(y * d.linesize[0] as usize), lw * 4);
                                dst[y * lw * 4..(y + 1) * lw * 4].copy_from_slice(src);
                            }
                        }
                        saida = Saida::Imagem;
                    }
                    (self.lib.frame_unref)(self.destino_q);
                } else if converter && cabe && lw > 0 && lh > 0 {
                    let (_, flags) = filtro_sws();
                    self.sws = (self.lib.sws_get_cached)(
                        self.sws,
                        f.width,
                        f.height,
                        f.format,
                        lw as c_int,
                        lh as c_int,
                        self.bgra,
                        flags,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    if !self.sws.is_null() {
                        let dst = [destino.as_mut_ptr() as *mut u8, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
                        let passo = [(lw * 4) as c_int, 0, 0, 0];
                        (self.lib.sws_scale)(self.sws, f.data.as_ptr() as *const *const u8, f.linesize.as_ptr(), 0, f.height, dst.as_ptr(), passo.as_ptr());
                        saida = Saida::Imagem;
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
            if !self.sws_novo.is_null() {
                (self.lib.sws_free)(self.sws_novo);
            }
            if !self.destino_q.is_null() {
                (self.lib.frame_free)(&mut self.destino_q);
            }
            (self.lib.frame_free)(&mut self.quadro);
            (self.lib.packet_free)(&mut self.pkt);
            (self.lib.free_context)(&mut self.ctx);
        }
    }
}
