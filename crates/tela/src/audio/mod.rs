//! Áudio do sistema: WASAPI loopback → Opus estéreo 48 kHz, em pacotes de 10 ms.
//! As mensagens usam a mesma sessão cifrada do vídeo e não acessam o microfone.

mod wasapi;

use opus2::{Application, Bitrate, Channels, Decoder, Encoder};
use silli_transporte::pacote::{tipo, MAGIA, VERSAO};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const AUDIO: u8 = 11;
pub const ESTADO_AUDIO: u8 = 12;
pub const RATE: u32 = 48_000;
pub const FRAME: usize = 480;
const SAMPLES: usize = FRAME * 2;
const MAX_OPUS: usize = 1200;
const MAX_QUEUE: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub ouvir: bool,
    pub silenciar: bool,
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ouvir: false,
            silenciar: true,
            volume: 1.0,
        }
    }
}

impl Settings {
    pub fn flags(self) -> u16 {
        u16::from(self.ouvir) | (u16::from(self.silenciar) << 1)
    }
}

#[derive(Debug)]
pub struct Packet {
    stream: u32,
    seq: u32,
    data: Vec<u8>,
}

fn packet(stream: u32, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut out = vec![MAGIA[0], MAGIA[1], VERSAO, AUDIO];
    out.extend_from_slice(&stream.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(data);
    out
}

pub fn parse(data: &[u8]) -> Option<Packet> {
    if tipo(data)? != AUDIO || data.len() <= 12 || data.len() > 12 + MAX_OPUS {
        return None;
    }
    let opus = &data[12..];
    if opus2::packet::get_nb_samples(opus, RATE).ok()? != FRAME {
        return None;
    }
    Some(Packet {
        stream: u32::from_le_bytes(data[4..8].try_into().ok()?),
        seq: u32::from_le_bytes(data[8..12].try_into().ok()?),
        data: opus.to_vec(),
    })
}

fn status_packet(active: bool, muted: bool, text: &str) -> Vec<u8> {
    let mut out = vec![
        MAGIA[0],
        MAGIA[1],
        VERSAO,
        ESTADO_AUDIO,
        u8::from(active) | (u8::from(muted) << 1),
    ];
    out.extend_from_slice(text.chars().take(200).collect::<String>().as_bytes());
    out
}

pub fn parse_status(data: &[u8]) -> Option<String> {
    if tipo(data)? != ESTADO_AUDIO || data.len() < 5 || data.len() > 805 {
        return None;
    }
    Some(std::str::from_utf8(&data[5..]).ok()?.to_string())
}

fn encoder() -> Result<Encoder, String> {
    let mut encoder =
        Encoder::new(RATE, Channels::Stereo, Application::LowDelay).map_err(|e| e.to_string())?;
    encoder
        .set_bitrate(Bitrate::Bits(128_000))
        .map_err(|e| e.to_string())?;
    encoder.set_vbr(false).map_err(|e| e.to_string())?;
    encoder.set_complexity(5).map_err(|e| e.to_string())?;
    Ok(encoder)
}

type Outgoing = Arc<Mutex<VecDeque<(Instant, Vec<u8>)>>>;

fn push_out(queue: &Outgoing, bytes: Vec<u8>) {
    if let Ok(mut queue) = queue.lock() {
        while queue.len() >= MAX_QUEUE {
            queue.pop_front();
        }
        queue.push_back((Instant::now(), bytes));
    }
}

pub struct Host {
    flags: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    queue: Outgoing,
    worker: Option<JoinHandle<()>>,
}

impl Host {
    pub fn new(report: impl Fn(String) + Send + 'static) -> Self {
        let flags = Arc::new(AtomicU16::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let queue: Outgoing = Arc::default();
        let (worker_flags, worker_stop, worker_queue) =
            (flags.clone(), stop.clone(), queue.clone());
        let worker = std::thread::spawn(move || {
            capture_loop(worker_flags, worker_stop, worker_queue, report)
        });
        Self {
            flags,
            stop,
            queue,
            worker: Some(worker),
        }
    }
    pub fn configure(&self, flags: u16) {
        self.flags.store(flags & 3, Ordering::Relaxed);
    }
    pub fn drain(&self) -> Vec<Vec<u8>> {
        let Ok(mut queue) = self.queue.lock() else {
            return vec![];
        };
        queue
            .drain(..)
            .filter(|(when, data)| {
                tipo(data) != Some(AUDIO) || when.elapsed() < Duration::from_millis(100)
            })
            .map(|(_, data)| data)
            .collect()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn capture_loop(
    flags: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    queue: Outgoing,
    report: impl Fn(String),
) {
    let mut capture: Option<wasapi::Capture> = None;
    let mut codec: Option<Encoder> = None;
    let mut pcm = VecDeque::new();
    let mut encoded = [0u8; MAX_OPUS];
    let mut frame = [0f32; SAMPLES];
    let mut stream = 0;
    let mut seq = 0;
    let mut last_flags = 0;
    let mut retry = Instant::now();
    let mut next_device_check = Instant::now();
    let mut next_status = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let desired = flags.load(Ordering::Relaxed);
        if desired & 1 == 0 {
            if capture.take().is_some() || last_flags & 1 != 0 {
                codec = None;
                pcm.clear();
                if let Ok(mut q) = queue.lock() {
                    q.clear();
                }
                push_out(&queue, status_packet(false, false, "Áudio desativado"));
                report(String::new());
            }
            last_flags = desired;
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let result = (|| -> Result<(), String> {
            if capture.is_none() {
                if Instant::now() < retry {
                    return Ok(());
                }
                let mut new_capture = wasapi::Capture::new()?;
                new_capture.silent(desired & 2 != 0)?;
                codec = Some(encoder()?);
                capture = Some(new_capture);
                pcm.clear();
                stream = u32::from_le_bytes(crate::config::aleatorio::<4>()) | 1;
                seq = 0;
                last_flags = desired;
                next_status = Instant::now();
                next_device_check = Instant::now() + Duration::from_secs(1);
            }
            let capture = capture.as_mut().unwrap();
            if last_flags != desired {
                capture.silent(desired & 2 != 0)?;
                last_flags = desired;
                next_status = Instant::now();
            }
            if Instant::now() >= next_status {
                let muted = capture.muted()?;
                let text = if muted {
                    "Áudio ativo · saída do PC acessado muda"
                } else {
                    "Áudio ativo · saída do PC acessado normal"
                };
                push_out(&queue, status_packet(true, muted, text));
                report(if muted {
                    "Áudio sendo compartilhado · saída deste PC muda".into()
                } else {
                    "Áudio sendo compartilhado · saída deste PC normal".into()
                });
                next_status = Instant::now() + Duration::from_secs(2);
            }
            if Instant::now() >= next_device_check {
                next_device_check = Instant::now() + Duration::from_secs(1);
                if !capture.is_default()? {
                    return Err("a saída padrão mudou; reiniciando o áudio".into());
                }
            }
            pcm.extend(capture.read()?.iter().copied());
            // Após uma pausa de agendamento, mantém só o som recente em vez de tocar uma fila antiga.
            while pcm.len() > SAMPLES * 10 {
                pcm.drain(..SAMPLES);
            }
            while pcm.len() >= SAMPLES {
                for value in &mut frame {
                    *value = pcm.pop_front().unwrap();
                }
                let n = codec
                    .as_mut()
                    .unwrap()
                    .encode_float(&frame, &mut encoded)
                    .map_err(|e| e.to_string())?;
                push_out(&queue, packet(stream, seq, &encoded[..n]));
                seq = seq.wrapping_add(1);
            }
            Ok(())
        })();
        if let Err(error) = result {
            last_flags = desired;
            capture = None; // Drop restaura o mute anterior, inclusive quando a captura falha.
            codec = None;
            pcm.clear();
            let text = format!("Áudio indisponível: {error}");
            push_out(&queue, status_packet(false, false, &text));
            report(text.clone());
            crate::registro::conexao(&text);
            retry = Instant::now() + Duration::from_secs(1);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    drop(capture); // Restaura o estado antes de confirmar o encerramento da sessão.
    report(String::new());
}

#[derive(Default)]
struct Jitter {
    stream: Option<u32>,
    next: Option<u32>,
    first: Option<u32>,
    pending: HashMap<u32, Vec<u8>>,
    received: Option<Instant>,
    waiting: Option<Instant>,
}

impl Jitter {
    /// Retorna true quando o decodificador/render precisa abandonar a fila anterior.
    fn insert(&mut self, packet: Packet, now: Instant) -> bool {
        let mut reset = self.stream != Some(packet.stream);
        if let Some(next) = self.next {
            let distance = packet.seq.wrapping_sub(next) as i32;
            if !reset && distance < 0 {
                return false;
            }
            reset |= distance > 12;
        }
        reset |= self.pending.len() >= 12 && !self.pending.contains_key(&packet.seq);
        if reset {
            *self = Self::default();
            self.stream = Some(packet.stream);
        }
        if self
            .first
            .is_none_or(|first| (packet.seq.wrapping_sub(first) as i32) < 0)
        {
            self.first = Some(packet.seq);
        }
        self.pending.entry(packet.seq).or_insert(packet.data);
        self.waiting.get_or_insert(now);
        self.received = Some(now);
        reset
    }
    fn ready(&mut self, now: Instant) -> bool {
        if self.next.is_none()
            && (self.pending.len() >= 3
                || self
                    .waiting
                    .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(50)))
        {
            self.next = self.first;
        }
        self.next.is_some()
    }
    fn take(&mut self) -> Option<Vec<u8>> {
        let next = self.next?;
        self.next = Some(next.wrapping_add(1));
        self.pending.remove(&next) // Ausência vira PLC no decoder, sem bloquear o vídeo.
    }
    fn stale(&self, now: Instant) -> bool {
        self.received
            .is_some_and(|t| now.duration_since(t) > Duration::from_millis(250))
    }
}

#[derive(Default)]
struct PlaybackState {
    settings: Settings,
    generation: u64,
    packets: VecDeque<Packet>,
}

pub struct Playback {
    state: Arc<Mutex<PlaybackState>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Playback {
    pub fn new(report_error: impl Fn(String) + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(PlaybackState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (worker_state, worker_stop) = (state.clone(), stop.clone());
        let worker =
            std::thread::spawn(move || playback_loop(worker_state, worker_stop, report_error));
        Self {
            state,
            stop,
            worker: Some(worker),
        }
    }
    pub fn configure(&self, settings: Settings) {
        if let Ok(mut state) = self.state.lock() {
            if state.settings.ouvir != settings.ouvir {
                state.generation = state.generation.wrapping_add(1);
                state.packets.clear();
            }
            state.settings = settings;
        }
    }
    pub fn reset(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.generation = state.generation.wrapping_add(1);
            state.packets.clear();
        }
    }
    pub fn push(&self, packet: Packet) {
        if let Ok(mut state) = self.state.lock() {
            if !state.settings.ouvir {
                return;
            }
            while state.packets.len() >= MAX_QUEUE {
                state.packets.pop_front();
            }
            state.packets.push_back(packet);
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn playback_loop(state: Arc<Mutex<PlaybackState>>, stop: Arc<AtomicBool>, report: impl Fn(String)) {
    let mut generation = 0;
    let mut renderer: Option<wasapi::Render> = None;
    let mut decoder: Option<Decoder> = None;
    let mut jitter = Jitter::default();
    let mut pcm = VecDeque::<f32>::new();
    let mut decoded = [0f32; SAMPLES];
    let mut retry = Instant::now();
    let mut next_device_check = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let (settings, incoming, changed) = {
            let Ok(mut state) = state.lock() else { break };
            let changed = generation != state.generation;
            generation = state.generation;
            (
                state.settings,
                state.packets.drain(..).collect::<Vec<_>>(),
                changed,
            )
        };
        if changed || !settings.ouvir || jitter.stale(Instant::now()) {
            renderer = None;
            decoder = None;
            jitter = Jitter::default();
            pcm.clear();
        }
        for packet in incoming {
            if jitter.insert(packet, Instant::now()) {
                renderer = None;
                decoder = None;
                pcm.clear();
            }
        }
        if !settings.ouvir || !jitter.ready(Instant::now()) || Instant::now() < retry {
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        let result = (|| -> Result<(), String> {
            if decoder.is_none() {
                decoder = Some(Decoder::new(RATE, Channels::Stereo).map_err(|e| e.to_string())?);
            }
            if renderer.is_none() {
                renderer = Some(wasapi::Render::new()?);
                next_device_check = Instant::now() + Duration::from_secs(1);
            }
            let render = renderer.as_mut().unwrap();
            if Instant::now() >= next_device_check {
                next_device_check = Instant::now() + Duration::from_secs(1);
                if !render.is_default()? {
                    return Err("a saída local mudou; reiniciando a reprodução".into());
                }
            }
            let available = render.available()?.min(RATE as usize / 5) * 2;
            while pcm.len() < available {
                let payload = jitter.take();
                let codec = decoder.as_mut().unwrap();
                let n = match codec.decode_float(
                    payload.as_deref().unwrap_or(&[]),
                    &mut decoded,
                    false,
                ) {
                    Ok(n) => n,
                    Err(_) => codec
                        .decode_float(&[], &mut decoded, false)
                        .map_err(|e| e.to_string())?,
                };
                if n != FRAME {
                    return Err("quadro Opus com duração inesperada".into());
                }
                let gain = if settings.volume.is_finite() {
                    settings.volume.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                pcm.extend(decoded.iter().map(|&v| (v * gain).clamp(-1.0, 1.0)));
            }
            if available > 0 {
                let written = render.write(&pcm.make_contiguous()[..available])?;
                pcm.drain(..written);
            }
            Ok(())
        })();
        if let Err(error) = result {
            renderer = None;
            decoder = None;
            pcm.clear();
            jitter = Jitter::default();
            report(format!("Não foi possível reproduzir o áudio: {error}"));
            retry = Instant::now() + Duration::from_secs(1);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "silencia temporariamente a saída do Windows para validar o caminho real"]
    fn caminho_real_wasapi_opus_cifrado_reproduz_e_restaura_mute() {
        let control = wasapi::Capture::new().unwrap();
        let previous = control.muted().unwrap();
        let host = Host::new(|_| {});
        let errors = Arc::new(Mutex::new(Vec::<String>::new()));
        let worker_errors = errors.clone();
        let playback = Playback::new(move |error| worker_errors.lock().unwrap().push(error));
        playback.configure(Settings {
            ouvir: true,
            silenciar: true,
            volume: 0.01,
        });
        // Declarado depois do Host: em caso de falha, o tom para antes de restaurar o mute.
        let mut source = wasapi::Render::new().unwrap();
        host.configure(3);
        let start = Instant::now();
        let mut active_muted = false;
        while start.elapsed() < Duration::from_secs(2) && !active_muted {
            for bytes in host.drain() {
                if tipo(&bytes) == Some(ESTADO_AUDIO) && bytes[4] & 3 == 3 {
                    active_muted = true;
                }
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert!(
            active_muted && control.muted().unwrap(),
            "captura precisa estar muda antes do tom"
        );
        let mut sender = silli_transporte::cifra::Cifra::nova([3; 32], [4; 32]);
        let mut receiver = silli_transporte::cifra::Cifra::nova([4; 32], [3; 32]);
        let mut frame = Vec::new();
        let mut rendered = 0;
        let mut packets = 0;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            let available = source.available().unwrap();
            frame.resize(available * 2, 0.0);
            for i in 0..available {
                let sample = ((rendered + i) as f32 * 440.0 * std::f32::consts::TAU / RATE as f32)
                    .sin()
                    * 0.05;
                frame[i * 2] = sample;
                frame[i * 2 + 1] = sample;
            }
            if available > 0 {
                rendered += source.write(&frame).unwrap() / 2;
            }
            for bytes in host.drain() {
                if tipo(&bytes) != Some(AUDIO) {
                    continue;
                }
                let encrypted = sender.sela(&bytes);
                let clear = receiver.abre(&encrypted).unwrap();
                playback.push(parse(&clear).unwrap());
                packets += 1;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        drop(source);
        drop(playback);
        host.configure(0);
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut disabled = false;
        while Instant::now() < deadline && !disabled {
            disabled = host
                .drain()
                .iter()
                .any(|b| tipo(b) == Some(ESTADO_AUDIO) && b[4] & 1 == 0);
            std::thread::sleep(Duration::from_millis(3));
        }
        assert!(
            disabled && control.muted().unwrap() == previous,
            "desligar áudio restaura o mute anterior"
        );
        drop(host);
        assert_eq!(control.muted().unwrap(), previous);
        assert!(
            packets > 80,
            "captura real deve produzir os frames Opus de 10 ms"
        );
        assert!(
            errors.lock().unwrap().is_empty(),
            "erros de reprodução: {:?}",
            errors.lock().unwrap()
        );
        eprintln!("Áudio real: {packets} pacotes Opus cifrados em 2 s; reprodução sem erro; mute anterior restaurado.");
    }

    fn sample_packet(stream: u32, seq: u32) -> Packet {
        Packet {
            stream,
            seq,
            data: vec![seq as u8],
        }
    }

    #[test]
    fn jitter_reordena_perda_e_wrap_sem_acumular_atraso() {
        let now = Instant::now();
        let mut jitter = Jitter::default();
        jitter.insert(sample_packet(7, u32::MAX), now);
        jitter.insert(sample_packet(7, 1), now);
        jitter.insert(sample_packet(7, 0), now);
        assert!(jitter.ready(now));
        assert_eq!(jitter.take(), Some(vec![255]));
        assert_eq!(jitter.take(), Some(vec![0]));
        assert_eq!(jitter.take(), Some(vec![1]));
        assert_eq!(jitter.take(), None, "pacote perdido vira PLC");
        assert!(!jitter.insert(sample_packet(7, 0), now));
        assert!(
            jitter.pending.is_empty(),
            "pacote atrasado já tocado não volta à fila"
        );
        assert!(
            jitter.insert(sample_packet(7, 90), now),
            "salto grande ressincroniza"
        );
        assert!(jitter.next.is_none());
        assert!(
            jitter.insert(sample_packet(8, 0), now),
            "nova captura abandona o stream antigo"
        );
    }

    #[test]
    fn opus_10ms_estereo_faz_ida_volta_com_pacote_cifrado_e_plc() {
        let mut encoder = encoder().unwrap();
        let mut decoder = Decoder::new(RATE, Channels::Stereo).unwrap();
        let mut input = [0f32; SAMPLES];
        for i in 0..FRAME {
            input[i * 2] = (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.2;
            input[i * 2 + 1] = input[i * 2];
        }
        let mut data = [0u8; MAX_OPUS];
        let len = encoder.encode_float(&input, &mut data).unwrap();
        assert!(
            len <= 200,
            "128 kbps em 10 ms cabe em uma mensagem UDP pequena"
        );
        let wire = packet(7, 3, &data[..len]);
        let mut sender = silli_transporte::cifra::Cifra::nova([1; 32], [2; 32]);
        let mut receiver = silli_transporte::cifra::Cifra::nova([2; 32], [1; 32]);
        let sealed = sender.sela(&wire);
        let clear = receiver.abre(&sealed).unwrap();
        let parsed = parse(&clear).unwrap();
        assert_eq!((parsed.stream, parsed.seq), (7, 3));
        let mut output = [0f32; SAMPLES];
        assert_eq!(
            decoder
                .decode_float(&parsed.data, &mut output, false)
                .unwrap(),
            FRAME
        );
        assert!(output.iter().any(|v| v.abs() > 0.01));
        assert_eq!(
            decoder.decode_float(&[], &mut output, false).unwrap(),
            FRAME
        );
        assert!(parse(&wire[..12]).is_none());
        assert_eq!(
            parse_status(&status_packet(true, true, "Saída muda · áudio ativo")).unwrap(),
            "Saída muda · áudio ativo"
        );
    }
}
