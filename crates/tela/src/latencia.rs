//! Medição ponta a ponta do caminho de vídeo em loopback.
//!
//! A janela GDI mostra o QPC em 32 blocos de 16×16 pixels. O quadro recebido é
//! decodificado pelo caminho normal e o código é lido diretamente da imagem.

use crate::anfitriao::{self, CfgCaptura};
use crate::codec::{CodecRuntime, Decodificador, Saida};
use crate::quadro::desembala;
use crate::util::abre;
use crate::win;
use silli_transporte::emissor::Emissor;
use silli_transporte::receptor::{EventoRx, Receptor};
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, FillRect, GdiFlush, GetStockObject, InvalidateRect, UpdateWindow,
    BLACK_BRUSH, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::WindowsAndMessaging::*;

const COLUNAS: usize = 8;
const LINHAS: usize = 4;
const CELULA: i32 = 16;
const LARGURA: i32 = COLUNAS as i32 * CELULA;
const ALTURA: i32 = LINHAS as i32 * CELULA;
const X_CODIGO: usize = 32;
const Y_CODIGO: usize = 32;
const MASCARA_TEMPO: u32 = 0x00ff_ffff;

static FREQUENCIA_QPC: AtomicU64 = AtomicU64::new(0);
static JANELA: AtomicIsize = AtomicIsize::new(0);

fn qpc_tempo() -> u32 {
    let mut contador = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut contador);
    }
    let freq = FREQUENCIA_QPC.load(Ordering::Relaxed).max(1) as u128;
    (((contador.max(0) as u128 * 10_000) / freq) as u32) & MASCARA_TEMPO
}

fn checksum(tempo: u32) -> u8 {
    let b = tempo.to_le_bytes();
    b[..3]
        .iter()
        .fold(0x5au8, |s, v| s.rotate_left(1).wrapping_add(*v) ^ 0xa7)
}

fn bits_codigo(tempo: u32) -> [bool; 32] {
    let t = tempo & MASCARA_TEMPO;
    let bruto = [t as u8, (t >> 8) as u8, (t >> 16) as u8, checksum(t)];
    std::array::from_fn(|i| bruto[i / 8] & (1 << (i % 8)) != 0)
}

#[cfg(test)]
fn decodifica(bytes: &[u8], largura: usize, altura: usize) -> Option<u32> {
    if largura < X_CODIGO + LARGURA as usize
        || altura < Y_CODIGO + ALTURA as usize
        || bytes.len() < largura * altura * 3 / 2
    {
        return None;
    }
    let amostras = std::array::from_fn(|i| {
        let x = X_CODIGO + (i % COLUNAS) * CELULA as usize + CELULA as usize / 2;
        let y = Y_CODIGO + (i / COLUNAS) * CELULA as usize + CELULA as usize / 2;
        bytes[y * largura + x]
    });
    decodifica_amostras(&amostras)
}

fn decodifica_amostras(amostras: &[u8; 32]) -> Option<u32> {
    let mut bruto = [0u8; 4];
    for (i, luma) in amostras.iter().enumerate() {
        if *luma >= 128 {
            bruto[i / 8] |= 1 << (i % 8);
        }
    }
    let tempo = u32::from(bruto[0]) | (u32::from(bruto[1]) << 8) | (u32::from(bruto[2]) << 16);
    (checksum(tempo) == bruto[3]).then_some(tempo)
}

unsafe extern "system" fn procedimento(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            for (i, bit) in bits_codigo(qpc_tempo()).into_iter().enumerate() {
                let x = (i % COLUNAS) as i32 * CELULA;
                let y = (i / COLUNAS) as i32 * CELULA;
                let r = RECT {
                    left: x,
                    top: y,
                    right: x + CELULA,
                    bottom: y + CELULA,
                };
                let pincel = GetStockObject(if bit { WHITE_BRUSH } else { BLACK_BRUSH });
                let _ = FillRect(dc, &r, windows::Win32::Graphics::Gdi::HBRUSH(pincel.0));
            }
            let _ = EndPaint(hwnd, &ps);
            let _ = GdiFlush();
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), 1);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct Sobreposicao {
    hwnd: HWND,
    thread: Option<JoinHandle<()>>,
}

impl Sobreposicao {
    fn nova(x: i32, y: i32) -> io::Result<Self> {
        let mut freq = 0i64;
        unsafe {
            QueryPerformanceFrequency(&mut freq).map_err(io::Error::other)?;
        }
        FREQUENCIA_QPC.store(freq.max(1) as u64, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("silli-latencia-gdi".into())
            .spawn(move || unsafe {
                let instancia = match GetModuleHandleW(None) {
                    Ok(m) => windows::Win32::Foundation::HINSTANCE(m.0),
                    Err(e) => {
                        let _ = tx.send(Err(io::Error::other(e)));
                        return;
                    }
                };
                let classe = WNDCLASSW {
                    lpfnWndProc: Some(procedimento),
                    hInstance: instancia,
                    lpszClassName: w!("SilliLatenciaQpc"),
                    ..Default::default()
                };
                if RegisterClassW(&classe) == 0 {
                    let _ = tx.send(Err(io::Error::last_os_error()));
                    return;
                }
                let hwnd = match CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    w!("SilliLatenciaQpc"),
                    w!(""),
                    WS_POPUP,
                    x,
                    y,
                    LARGURA,
                    ALTURA,
                    None,
                    None,
                    Some(instancia),
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = tx.send(Err(io::Error::other(e)));
                        return;
                    }
                };
                JANELA.store(hwnd.0 as isize, Ordering::Relaxed);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    LARGURA,
                    ALTURA,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = SetTimer(Some(hwnd), 1, 1, None);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
                let _ = GdiFlush();
                let _ = tx.send(Ok(hwnd.0 as isize));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                JANELA.store(0, Ordering::Relaxed);
            })
            .map_err(io::Error::other)?;
        let hwnd = HWND(rx.recv().map_err(io::Error::other)?? as *mut _);
        Ok(Self {
            hwnd,
            thread: Some(thread),
        })
    }
}

impl Drop for Sobreposicao {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn thread_receptor(
    sock: UdpSocket,
    parar: Arc<AtomicBool>,
    amostras: Arc<Mutex<Vec<u64>>>,
    quadros: Arc<AtomicU64>,
    custo_decode: Arc<Mutex<Vec<u64>>>,
) -> io::Result<()> {
    let lib = CodecRuntime::carrega().map_err(io::Error::other)?;
    let mut rx = Receptor::new(sock);
    // This diagnostic deliberately exercises the unauthenticated local test transport.
    rx.permite_video_sem_cifra(true);
    let mut dec: Option<(Decodificador<'_>, crate::rtp::Codec)> = None;
    let mut luma = [0u8; 32];
    let mut nv12 = Vec::new();
    while !parar.load(Ordering::Relaxed) {
        for evento in rx.passo(Duration::from_millis(3))? {
            let EventoRx::Quadro(q) = evento else {
                continue;
            };
            let Some((cab, dados)) = desembala(&q.dados) else {
                continue;
            };
            let novo = dec.as_ref().is_none_or(|(_, codec)| *codec != cab.codec);
            if novo {
                let d = Decodificador::novo(&lib, cab.codec).map_err(io::Error::other)?;
                println!(
                    "  decoder {}: FFmpeg {}",
                    cab.codec.rotulo(),
                    if d.usa_d3d11_va() { "D3D11VA" } else { "CPU" }
                );
                dec = Some((d, cab.codec));
            }
            let (d, _) = dec.as_mut().unwrap();
            let (largura, altura) = (cab.largura as usize, cab.altura as usize);
            nv12.resize(largura * altura * 3 / 2, 0);
            let inicio_decode = std::time::Instant::now();
            let saida = d.alimenta(dados, true, &mut nv12, largura, altura);
            custo_decode
                .lock()
                .unwrap()
                .push(inicio_decode.elapsed().as_micros() as u64);
            if matches!(saida, Saida::Imagem) {
                for (i, amostra) in luma.iter_mut().enumerate() {
                    let x = X_CODIGO + (i % COLUNAS) * CELULA as usize + CELULA as usize / 2;
                    let y = Y_CODIGO + (i / COLUNAS) * CELULA as usize + CELULA as usize / 2;
                    *amostra = nv12[y * largura + x];
                }
                quadros.fetch_add(1, Ordering::Relaxed);
                if let Some(t) = decodifica_amostras(&luma) {
                    let agora = qpc_tempo();
                    let decimos = (agora.wrapping_sub(t)) & MASCARA_TEMPO;
                    if decimos < 0x0080_0000 {
                        amostras.lock().unwrap().push(u64::from(decimos) * 100);
                    }
                }
            }
        }
    }
    Ok(())
}

fn percentil_us(amostras: &[u64], p: f64) -> u64 {
    if amostras.is_empty() {
        return 0;
    }
    let mut ordenadas = amostras.to_vec();
    ordenadas.sort_unstable();
    ordenadas[((ordenadas.len() - 1) as f64 * p).round() as usize]
}

pub fn executa(args: &[String]) -> io::Result<()> {
    let segundos: f64 = crate::util::num(args, "--segundos", 15.0)?;
    let segundos = segundos.clamp(5.0, 120.0);
    let monitor = crate::util::num(args, "--monitor", 0u32)?;
    let mut cfg = CfgCaptura::default();
    cfg.medir_estagios = true;
    if let Some(nome) = crate::util::opcao(args, "--encoder") {
        cfg.encoders = match nome {
            "auto" => vec!["mf-d3d11", "mf", "openh264"],
            "mf" => vec!["mf-d3d11", "mf"],
            "mf-cpu" => vec!["mf"],
            "openh264" => vec!["openh264"],
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--encoder aceita auto, mf, mf-cpu ou openh264",
                ))
            }
        };
    }
    let ret = win::monitor_da_saida(monitor)
        .ok_or_else(|| io::Error::other(format!("monitor {monitor} indisponível")))?;
    let _sobreposicao = Sobreposicao::nova(ret.x + 32, ret.y + 32)?;

    let sock_rx = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
    let alvo = SocketAddr::from(([127, 0, 0, 1], sock_rx.local_addr()?.port()));
    let parar = Arc::new(AtomicBool::new(false));
    let amostras = Arc::new(Mutex::new(Vec::new()));
    let quadros = Arc::new(AtomicU64::new(0));
    let custo_decode = Arc::new(Mutex::new(Vec::new()));
    let p = parar.clone();
    let a = amostras.clone();
    let q = quadros.clone();
    let d = custo_decode.clone();
    let receptor = thread::Builder::new()
        .name("silli-latencia-decodifica".into())
        .spawn(move || thread_receptor(sock_rx, p, a, q, d))
        .map_err(io::Error::other)?;

    let execucao = (|| {
        let sock_tx = abre(SocketAddr::from(([0, 0, 0, 0], 0)), 4 << 20, 256 << 10)?;
        let em = Emissor::conecta(sock_tx, alvo, anfitriao::config_emissor(20.0))?;
        println!("Medindo por {segundos:.0} s em 127.0.0.1; o quadrado de 128×64 px não ativa nem toma foco.");
        println!("Amostras válidas dependem de o código sobreviver ao encoder.");
        thread::Builder::new()
            .name("silli-latencia-captura".into())
            .spawn(move || {
                anfitriao::sessao(em, cfg, monitor, segundos, &AtomicBool::new(false), None)
            })
            .map_err(io::Error::other)?
            .join()
            .map_err(|_| io::Error::other("thread de captura falhou"))?
    })();
    parar.store(true, Ordering::Relaxed);
    let resultado_rx = receptor
        .join()
        .map_err(|_| io::Error::other("thread de decodificação falhou"))?;
    execucao?;
    resultado_rx?;

    let s = amostras.lock().unwrap();
    let p50 = percentil_us(&s, 0.50) as f64 / 1000.0;
    let p95 = percentil_us(&s, 0.95) as f64 / 1000.0;
    println!("Latência captura→compressão→loopback→decodificação: p50 {p50:.1} ms · p95 {p95:.1} ms · {} amostras válidas / {} quadros", s.len(), quadros.load(Ordering::Relaxed));
    let dec = custo_decode.lock().unwrap();
    let dec_p50 = percentil_us(&dec, 0.50) as f64 / 1000.0;
    let dec_p95 = percentil_us(&dec, 0.95) as f64 / 1000.0;
    println!("  decodificação + conversão atual: p50 {dec_p50:.1} ms · p95 {dec_p95:.1} ms");
    if s.is_empty() {
        return Err(io::Error::other(
            "nenhum código de barras válido foi decodificado",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn codigo_tem_checksum_e_resiste_ao_wrap() {
        let tempo = 0x00fe_dcba;
        let bits = bits_codigo(tempo);
        let mut bruto = [0u8; 4];
        for (i, b) in bits.into_iter().enumerate() {
            if b {
                bruto[i / 8] |= 1 << (i % 8);
            }
        }
        let lido = u32::from(bruto[0]) | (u32::from(bruto[1]) << 8) | (u32::from(bruto[2]) << 16);
        assert_eq!(lido, tempo);
        assert_eq!(bruto[3], checksum(tempo));
        assert!(((5u32.wrapping_sub(0x00ff_fffd)) & MASCARA_TEMPO) < 10);
    }

    #[test]
    fn luma_le_codigo_em_imagem_sintetica() {
        let (w, h) = (1920usize, 1080usize);
        let t = 0x0012_3456;
        let mut img = vec![16u8; w * h * 3 / 2];
        for (i, bit) in bits_codigo(t).into_iter().enumerate() {
            let v = if bit { 235 } else { 16 };
            let x0 = X_CODIGO + (i % COLUNAS) * CELULA as usize;
            let y0 = Y_CODIGO + (i / COLUNAS) * CELULA as usize;
            for y in y0..y0 + CELULA as usize {
                for x in x0..x0 + CELULA as usize {
                    let p = y * w + x;
                    img[p] = v;
                }
            }
        }
        assert_eq!(decodifica(&img, w, h), Some(t));
        let p = (Y_CODIGO + 8) * w + X_CODIGO + 8;
        img[p] = if img[p] == 235 { 16 } else { 235 };
        assert_ne!(decodifica(&img, w, h), Some(t));
    }
}
