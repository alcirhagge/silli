//! Capture/encoding never blocks the authenticated transport's heartbeat or input.
//! A desktop change destroys the entire capture worker and creates a fresh one,
//! avoiding SetThreadDesktop on a thread that Media Foundation may have bound to a window.
use crate::{
    anfitriao::CfgCaptura,
    captura_dxgi::{self, Capturador},
    codec::{CodecRuntime, Codificador},
    quadro::{embala, CabQuadro},
    servico, win,
};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub struct Frame {
    pub packet: Vec<u8>,
    pub width: u16,
    pub height: u16,
}

struct MedidorEstagios {
    ativo: bool,
    janela: Instant,
    enviados: u32,
    novos: u32,
    repetidos: u32,
    captura_us: Vec<u64>,
    encoder_us: Vec<u64>,
    intervalo_us: Vec<u64>,
    status: Arc<std::sync::Mutex<String>>,
}

impl MedidorEstagios {
    fn novo(ativo: bool, status: Arc<std::sync::Mutex<String>>) -> Self {
        Self {
            ativo,
            janela: Instant::now(),
            enviados: 0,
            novos: 0,
            repetidos: 0,
            captura_us: Vec::new(),
            encoder_us: Vec::new(),
            intervalo_us: Vec::new(),
            status,
        }
    }

    fn amostra(&mut self, captura_us: u64, encoder_us: u64, intervalo_us: u64, novo: bool) {
        if !self.ativo {
            return;
        }
        self.enviados += 1;
        if novo {
            self.novos += 1;
            if captura_us > 0 {
                self.captura_us.push(captura_us);
            }
            if intervalo_us > 0 {
                self.intervalo_us.push(intervalo_us);
            }
        } else {
            self.repetidos += 1;
        }
        if encoder_us > 0 {
            self.encoder_us.push(encoder_us);
        }
        let decorrido = self.janela.elapsed();
        if decorrido < Duration::from_secs(1) {
            return;
        }

        let (captura50, captura95) = percentis_ms(&mut self.captura_us);
        let (encoder50, encoder95) = percentis_ms(&mut self.encoder_us);
        let (intervalo50, intervalo95) = percentis_ms(&mut self.intervalo_us);
        let qps = self.enviados as f64 / decorrido.as_secs_f64();
        let status = format!("{qps:.1} qps · captura {captura50:.2}/{captura95:.2} ms · encoder {encoder50:.2}/{encoder95:.2} ms · DXGI {intervalo50:.1}/{intervalo95:.1} ms p50/p95 · {} quadros novos, {} repetidos", self.novos, self.repetidos);
        println!("  estágio vídeo: {status}");
        if let Ok(mut atual) = self.status.lock() {
            *atual = status;
        }
        self.janela = Instant::now();
        self.enviados = 0;
        self.novos = 0;
        self.repetidos = 0;
        self.captura_us.clear();
        self.encoder_us.clear();
        self.intervalo_us.clear();
    }
}

fn percentis_ms(amostras: &mut [u64]) -> (f64, f64) {
    if amostras.is_empty() {
        return (0.0, 0.0);
    }
    amostras.sort_unstable();
    let i50 = ((amostras.len() - 1) as f64 * 0.50).round() as usize;
    let i95 = ((amostras.len() - 1) as f64 * 0.95).round() as usize;
    (amostras[i50] as f64 / 1000.0, amostras[i95] as f64 / 1000.0)
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    pub thread: JoinHandle<()>,
    pub frames: Receiver<Frame>,
    pub status: Arc<std::sync::Mutex<String>>,
}
impl Worker {
    pub fn start(cfg: CfgCaptura, monitor: u32) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let status = Arc::new(std::sync::Mutex::new(String::new()));
        let status2 = status.clone();
        let (tx, frames) = mpsc::sync_channel(2);
        let thread = std::thread::Builder::new()
            .name("captura-desktop".into())
            .spawn(move || {
                if let Err(e) = capture(&cfg, monitor, &stop2, &tx, status2.clone()) {
                    if let Ok(mut atual) = status2.lock() {
                        *atual = format!("aguardando desktop/captura: {e}");
                    }
                    crate::registro::conexao(&format!(
                        "captura: {e}; aguardando desktop disponível"
                    ));
                }
            })
            .expect("thread de captura");
        Self {
            stop,
            thread,
            frames,
            status,
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
fn interrupted(stop: &AtomicBool) -> bool {
    stop.load(Ordering::Relaxed) || servico::parando() || servico::desktop_mudou()
}
fn capture(
    cfg: &CfgCaptura,
    monitor: u32,
    stop: &AtomicBool,
    tx: &SyncSender<Frame>,
    status: Arc<std::sync::Mutex<String>>,
) -> io::Result<()> {
    servico::segue_desktop()?;
    let lib = CodecRuntime::carrega().map_err(io::Error::other)?;
    let mut cap = Capturador::novo(monitor)?;
    let r =
        win::monitor_da_saida(monitor).ok_or_else(|| io::Error::other("monitor indisponível"))?;
    let (w, h) = (r.w as u16, r.h as u16);
    let monitors = win::conta_monitores().max(1) as u8;
    let mut selected = None;
    for &name in &cfg.encoders {
        if interrupted(stop) {
            return Ok(());
        }
        let device = cap.device();
        let context = cap.contexto();
        let gpu = (name == "mf-d3d11").then_some((&device, &context));
        let mut enc = match Codificador::novo(
            &lib, cfg.codec, name, w as usize, h as usize, cfg.fps, cfg.mbps, cfg.fatias, gpu,
        ) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(3) && !interrupted(stop) {
            let result = if enc.gpu_d3d11 {
                cap.proximo_com(30, |texture, pts| {
                    enc.codifica_gpu(texture, pts, true)
                        .map(|(bytes, key)| (Vec::new(), pts, bytes, key))
                        .map_err(io::Error::other)
                })
            } else {
                cap.proximo(30)?
                    .map(|q| {
                        enc.codifica(&q.bgra, q.pts, true)
                            .map(|(bytes, key)| (q.bgra, q.pts, bytes, key))
                            .map_err(io::Error::other)
                    })
                    .transpose()
            };
            match result {
                Ok(Some((bgra, pts, bytes, key))) if !bytes.is_empty() => {
                    selected = Some((enc, bgra, pts, bytes, key));
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        if selected.is_some() {
            break;
        }
    }
    let Some((mut enc, mut last_bgra, mut last_pts, bytes, key)) = selected else {
        return Err(io::Error::other("desktop/encoder indisponível"));
    };
    if let Ok(mut atual) = status.lock() {
        *atual = format!(
            "captura ativa · monitor {} · {}x{} · {}",
            monitor + 1,
            w,
            h,
            enc.nome
        );
    }
    let mut metricas = MedidorEstagios::novo(cfg.medir_estagios, status);
    let mut last_source_pts = Some(last_pts);
    let mut send = |bytes: Vec<u8>,
                    key: bool,
                    captura_us: u64,
                    encoder_us: u64,
                    intervalo_us: u64,
                    novo: bool|
     -> bool {
        metricas.amostra(captura_us, encoder_us, intervalo_us, novo);
        let packet = embala(
            CabQuadro {
                codec: cfg.codec,
                chave: key,
                largura: w,
                altura: h,
                monitor: monitor as u8,
                monitores: monitors,
            },
            &bytes,
        );
        tx.send(Frame {
            packet,
            width: w,
            height: h,
        })
        .is_ok()
    };
    if !send(bytes, key, 0, 0, 0, true) {
        return Ok(());
    }
    crate::registro::conexao(&format!(
        "captura iniciada: desktop {}, monitor {}, {}x{}, {}",
        servico::nome_desktop(),
        monitor + 1,
        w,
        h,
        enc.nome
    ));
    let mut last_send = Instant::now();
    let mut last_idr = last_pts;
    let interval = Duration::from_secs_f64(1.0 / cfg.fps.max(1) as f64);
    let repeat = Duration::from_secs_f64(1.0 / 30.0);
    let mut changed = false;
    let mut pending_capture_us = 0;
    let mut pending_interval_us = 0;
    let mut next_desktop_check = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) || servico::parando() {
            return Ok(());
        }
        if Instant::now() >= next_desktop_check {
            if servico::desktop_mudou() {
                return Ok(());
            }
            next_desktop_check = Instant::now() + Duration::from_millis(50);
        }
        if enc.gpu_d3d11 {
            let ready = last_send.elapsed() >= interval;
            if ready {
                let chamada = Instant::now();
                let mut encoder_us = 0;
                let result = cap.proximo_com(2, |texture, pts| {
                    let inicio_encoder = Instant::now();
                    let result = enc
                        .codifica_gpu(texture, pts, pts.saturating_sub(last_idr) >= 20_000)
                        .map(|(bytes, key)| (pts, bytes, key))
                        .map_err(io::Error::other);
                    encoder_us = inicio_encoder.elapsed().as_micros() as u64;
                    result
                })?;
                let captura_us = chamada
                    .elapsed()
                    .as_micros()
                    .saturating_sub(encoder_us as u128) as u64;
                let result = if let Some((pts, bytes, key)) = result {
                    let intervalo_us = last_source_pts
                        .map(|anterior| pts.saturating_sub(anterior).max(0) as u64 * 100)
                        .unwrap_or(0);
                    last_source_pts = Some(pts);
                    Some((pts, bytes, key, captura_us, encoder_us, intervalo_us, true))
                } else if last_send.elapsed() >= repeat {
                    let pts = captura_dxgi::qpc_100us();
                    let inicio_encoder = Instant::now();
                    let (bytes, key) = enc
                        .codifica_gpu_repetido(pts, pts.saturating_sub(last_idr) >= 20_000)
                        .map_err(io::Error::other)?;
                    let encoder_us = inicio_encoder.elapsed().as_micros() as u64;
                    Some((pts, bytes, key, 0, encoder_us, 0, false))
                } else {
                    None
                };
                if let Some((pts, bytes, key, captura_us, encoder_us, intervalo_us, novo)) = result
                {
                    if !bytes.is_empty() {
                        if !send(bytes, key, captura_us, encoder_us, intervalo_us, novo) {
                            return Ok(());
                        }
                        if key {
                            last_idr = pts
                        }
                    }
                    last_send = Instant::now();
                }
            } else {
                cap.proximo_com(2, |_, _| Ok(()))?;
            }
        } else {
            let inicio_captura = Instant::now();
            if let Some(q) = cap.proximo(2)? {
                pending_capture_us = inicio_captura.elapsed().as_micros() as u64;
                pending_interval_us = last_source_pts
                    .map(|anterior| q.pts.saturating_sub(anterior).max(0) as u64 * 100)
                    .unwrap_or(0);
                last_source_pts = Some(q.pts);
                last_bgra = q.bgra;
                last_pts = q.pts;
                changed = true;
            }
            if (changed && last_send.elapsed() >= interval) || last_send.elapsed() >= repeat {
                let novo = changed;
                let pts = if changed {
                    last_pts
                } else {
                    captura_dxgi::qpc_100us()
                };
                let inicio_encoder = Instant::now();
                let (bytes, key) = enc
                    .codifica(&last_bgra, pts, pts.saturating_sub(last_idr) >= 20_000)
                    .map_err(io::Error::other)?;
                let encoder_us = inicio_encoder.elapsed().as_micros() as u64;
                if !bytes.is_empty() {
                    if !send(
                        bytes,
                        key,
                        if novo { pending_capture_us } else { 0 },
                        encoder_us,
                        if novo { pending_interval_us } else { 0 },
                        novo,
                    ) {
                        return Ok(());
                    }
                    if key {
                        last_idr = pts
                    }
                }
                changed = false;
                pending_capture_us = 0;
                pending_interval_us = 0;
                last_send = Instant::now();
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
