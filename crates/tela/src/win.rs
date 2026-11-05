//! Pedaços do Windows: DPI, monitores, injeção de mouse/teclado e gancho de teclado.

use crate::entrada::Ev;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Trabalha em pixels físicos (sem o Windows "esticar" a janela em escala 125%/150%).
pub fn dpi_real() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Retangulo {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Retângulo, no desktop, da saída `idx` da placa 0 — a mesma numeração que o ddagrab usa.
pub fn monitor_da_saida(idx: u32) -> Option<Retangulo> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let a = f.EnumAdapters1(0).ok()?;
        let o = a.EnumOutputs(idx).ok()?;
        let d = o.GetDesc().ok()?;
        let r = d.DesktopCoordinates;
        Some(Retangulo { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}

/// Quantos monitores a placa 0 tem (os que dá pra capturar).
pub fn conta_monitores() -> u32 {
    (0..16).take_while(|&i| monitor_da_saida(i).is_some()).count() as u32
}

// ---------------------------------------------------------------- injeção (PC acessado)

pub struct Injetor {
    mon: Retangulo,
    virt: Retangulo,
}

impl Injetor {
    pub fn novo(mon: Retangulo) -> Self {
        let virt = unsafe {
            Retangulo {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
            }
        };
        Self { mon, virt }
    }

    /// Converte pixel da imagem → coordenada absoluta 0..65535 do desktop virtual inteiro.
    fn absoluto(&self, x: u16, y: u16, img_w: u16, img_h: u16) -> (i32, i32) {
        let dx = self.mon.x as f64 + x as f64 * self.mon.w as f64 / img_w.max(1) as f64;
        let dy = self.mon.y as f64 + y as f64 * self.mon.h as f64 / img_h.max(1) as f64;
        let nx = ((dx - self.virt.x as f64) * 65535.0 / (self.virt.w - 1) as f64).round();
        let ny = ((dy - self.virt.y as f64) * 65535.0 / (self.virt.h - 1) as f64).round();
        (nx.clamp(0.0, 65535.0) as i32, ny.clamp(0.0, 65535.0) as i32)
    }

    pub fn aplica(&self, ev: Ev, img_w: u16, img_h: u16) {
        let mouse = |dx: i32, dy: i32, dados: i32, f: MOUSE_EVENT_FLAGS| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: dados as u32, dwFlags: f, time: 0, dwExtraInfo: 0 } },
        };
        let entrada = match ev {
            Ev::Move { x, y } => {
                let (nx, ny) = self.absoluto(x, y, img_w, img_h);
                mouse(nx, ny, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)
            }
            Ev::Botao { botao, desce } => {
                let f = match (botao, desce) {
                    (0, true) => MOUSEEVENTF_LEFTDOWN,
                    (0, false) => MOUSEEVENTF_LEFTUP,
                    (1, true) => MOUSEEVENTF_RIGHTDOWN,
                    (1, false) => MOUSEEVENTF_RIGHTUP,
                    (_, true) => MOUSEEVENTF_MIDDLEDOWN,
                    (_, false) => MOUSEEVENTF_MIDDLEUP,
                };
                mouse(0, 0, 0, f)
            }
            Ev::Roda { dy, dx } => {
                if dy != 0 {
                    envia(&[mouse(0, 0, dy as i32, MOUSEEVENTF_WHEEL)]);
                }
                if dx == 0 {
                    return;
                }
                mouse(0, 0, dx as i32, MOUSEEVENTF_HWHEEL)
            }
            Ev::Tecla { scan, estendida, desce } => {
                let mut f = KEYEVENTF_SCANCODE;
                if estendida {
                    f |= KEYEVENTF_EXTENDEDKEY;
                }
                if !desce {
                    f |= KEYEVENTF_KEYUP;
                }
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: scan, dwFlags: f, time: 0, dwExtraInfo: 0 } },
                }
            }
            Ev::Controle { .. } => return,
        };
        envia(&[entrada]);
    }
}

fn envia(i: &[INPUT]) {
    unsafe {
        SendInput(i, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------- gancho de teclado (quem vê)

static JANELA: AtomicIsize = AtomicIsize::new(0);
static CAPTURA: AtomicBool = AtomicBool::new(false);
static SAIDA: Mutex<Option<mpsc::Sender<Ev>>> = Mutex::new(None);
static APERTADAS: Mutex<Vec<(u16, bool)>> = Mutex::new(Vec::new());
static ACORDA: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static PEDIU_TELA_CHEIA: AtomicBool = AtomicBool::new(false);
static PEDIU_MONITOR: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);
/// Tecla de atalho engolida na descida: a subida dela também não vai pro outro lado.
static ENGOLIDA: AtomicU32 = AtomicU32::new(0);

const VK_ENTER: u32 = 0x0D;
const VK_M: u32 = 0x4D;

fn manda(ev: Ev) {
    if let Ok(s) = SAIDA.lock() {
        if let Some(tx) = s.as_ref() {
            let _ = tx.send(ev);
        }
    }
}

// ---- diagnóstico (só teclas de SISTEMA: Tab, F4, Win, Esc, Alt — nunca letras/números)

static DIAG: Mutex<Option<mpsc::Sender<String>>> = Mutex::new(None);
static EVENTOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Botões do mouse que estão "apertados" lá no outro PC (bit 0 esq., 1 dir., 2 meio).
static BOTOES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn diag(s: String) {
    if let Ok(d) = DIAG.lock() {
        if let Some(tx) = d.as_ref() {
            let _ = tx.send(s);
        }
    }
}

fn eh_tecla_de_sistema(vk: u32) -> bool {
    matches!(vk, 0x09 | 0x73 | 0x5B | 0x5C | 0x1B | 0xA4 | 0xA5 | 0x12)
}

fn nome_vk(vk: u32) -> &'static str {
    match vk {
        0x09 => "Tab",
        0x73 => "F4",
        0x5B | 0x5C => "Win",
        0x1B => "Esc",
        _ => "Alt",
    }
}

fn hora() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) as u64;
    format!("{:02}:{:02}:{:02}.{:03}Z", (ms / 3_600_000) % 24, (ms / 60_000) % 60, (ms / 1000) % 60, ms % 1000)
}

/// Grava o diagnóstico em %APPDATA%\Silli\teclado-diag.log (numa thread à parte: o gancho não
/// pode esperar disco). Passou de 512 KB, recomeça.
fn liga_diagnostico() {
    let (tx, rx) = mpsc::channel::<String>();
    *DIAG.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        use std::io::Write;
        let p = crate::config::pasta().join("teclado-diag.log");
        let _ = std::fs::create_dir_all(crate::config::pasta());
        for linha in rx {
            if std::fs::metadata(&p).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
                let _ = std::fs::remove_file(&p);
            }
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = writeln!(f, "{} {linha}", hora());
            }
        }
    });
}

/// A janela avisa quais botões mandou "apertar" lá — o vigia solta se o foco sair.
pub fn marca_botao(i: u8, desce: bool) {
    if desce {
        BOTOES.fetch_or(1 << i, Ordering::Relaxed);
    } else {
        BOTOES.fetch_and(!(1 << i), Ordering::Relaxed);
    }
}

/// Com a sessão ativa e a janela do Silli em foco, TODA tecla vai pro outro PC (inclusive Win,
/// Alt+Tab…) e não age aqui. Exceções (atalhos do Silli): Ctrl+Alt+Enter = tela cheia,
/// Ctrl+Alt+M = próximo monitor. As teclas vão direto pra rede, sem esperar a janela redesenhar.
unsafe extern "system" fn gancho(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    EVENTOS.fetch_add(1, Ordering::Relaxed);
    if code == HC_ACTION as i32 {
        let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let captura = CAPTURA.load(Ordering::Relaxed);
        if captura && eh_tecla_de_sistema(k.vkCode) {
            let alvo = JANELA.load(Ordering::Relaxed);
            let fg = GetForegroundWindow().0 as isize;
            let injetada = (k.flags & LLKHF_INJECTED).0 != 0;
            let desce = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let decisao = if injetada {
                "PASSOU (tecla injetada por outro programa)".to_string()
            } else if fg != alvo {
                format!("PASSOU (em foco: janela {fg:#x}, Silli é {alvo:#x})")
            } else {
                "capturada".to_string()
            };
            diag(format!("{} {} → {decisao}", nome_vk(k.vkCode), if desce { "desce" } else { "sobe" }));
        }
    }
    if code == HC_ACTION as i32 && CAPTURA.load(Ordering::Relaxed) {
        let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let alvo = JANELA.load(Ordering::Relaxed);
        let injetada = (k.flags & LLKHF_INJECTED).0 != 0;
        if alvo != 0 && GetForegroundWindow().0 as isize == alvo && !injetada {
            let msg = wparam.0 as u32;
            let desce = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            match k.vkCode {
                0xA2 | 0xA3 | 0x11 => CTRL.store(desce, Ordering::Relaxed),
                0xA4 | 0xA5 | 0x12 => ALT.store(desce, Ordering::Relaxed),
                _ => {}
            }
            let atalho = CTRL.load(Ordering::Relaxed) && ALT.load(Ordering::Relaxed);
            if desce && atalho && (k.vkCode == VK_ENTER || k.vkCode == VK_M) {
                if k.vkCode == VK_ENTER {
                    PEDIU_TELA_CHEIA.store(true, Ordering::Relaxed);
                } else {
                    PEDIU_MONITOR.store(true, Ordering::Relaxed);
                }
                ENGOLIDA.store(k.vkCode, Ordering::Relaxed);
                if let Some(a) = ACORDA.get() {
                    a();
                }
                return LRESULT(1);
            }
            if !desce && ENGOLIDA.load(Ordering::Relaxed) == k.vkCode {
                ENGOLIDA.store(0, Ordering::Relaxed);
                return LRESULT(1);
            }
            let tecla = (k.scanCode as u16, (k.flags & LLKHF_EXTENDED).0 != 0);
            if let Ok(mut a) = APERTADAS.lock() {
                a.retain(|t| *t != tecla);
                if desce {
                    a.push(tecla);
                }
            }
            manda(Ev::Tecla { scan: tecla.0, estendida: tecla.1, desce });
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Instala o gancho numa THREAD SÓ DELE, com laço de mensagens próprio e prioridade alta.
///
/// Por quê: o Windows chama o gancho pela fila de mensagens da thread que o instalou e, se ele
/// demora (padrão ~300 ms – 1 s), REMOVE o gancho em silêncio. Na thread da janela — que sobe 60
/// imagens 1080p/s pra placa de vídeo — isso acontecia e o teclado "parava de funcionar" (05/11).
pub fn instala_gancho(saida: mpsc::Sender<Ev>, acorda: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
    *SAIDA.lock().unwrap() = Some(saida);
    let _ = ACORDA.set(Box::new(acorda));
    liga_diagnostico();
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("gancho-teclado".into())
        .spawn(move || unsafe {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let instala = || GetModuleHandleW(None).map_err(|e| e.to_string()).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), Some(m.into()), 0).map_err(|e| e.to_string()));
            let r = instala();
            let mut atual = r.as_ref().ok().copied();
            let _ = tx.send(r.map(|_| ()));
            if atual.is_none() {
                return;
            }
            // A cada 15 s reinstala: se o Windows tiver tirado o gancho em silêncio, ele volta.
            let _ = SetTimer(None, 0, 15_000, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER {
                    if let Ok(novo) = instala() {
                        if let Some(velho) = atual.replace(novo) {
                            let _ = UnhookWindowsHookEx(velho);
                        }
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .map_err(|e| e.to_string())?;
    // Vigia do foco: independe da janela redesenhar (minimizada ela nem redesenha). Saiu o foco
    // com tecla ou botão apertado lá → solta tudo lá, pra nada ficar preso.
    std::thread::Builder::new()
        .name("vigia-foco".into())
        .spawn(|| {
            let mut tinha = false;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(25));
                let foco = CAPTURA.load(Ordering::Relaxed) && janela_em_foco();
                if tinha && !foco {
                    let teclas = APERTADAS.lock().map(|a| a.len()).unwrap_or(0);
                    solta_tudo();
                    let b = BOTOES.swap(0, Ordering::Relaxed);
                    for i in 0..3u8 {
                        if b & (1 << i) != 0 {
                            manda(Ev::Botao { botao: i, desce: false });
                        }
                    }
                    if teclas > 0 || b != 0 {
                        diag(format!("perdeu o foco: soltei {teclas} tecla(s) e {} botão(ões) no outro PC", b.count_ones()));
                    }
                }
                tinha = foco;
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

pub fn define_janela(hwnd: isize) {
    JANELA.store(hwnd, Ordering::Relaxed);
}

/// Liga/desliga a captura de teclado (só com sessão ativa).
pub fn captura(ativa: bool) {
    CAPTURA.store(ativa, Ordering::Relaxed);
}

/// Solta no outro lado tudo que estava apertado (ao perder o foco), pra nada ficar "preso".
pub fn solta_tudo() {
    let soltar: Vec<(u16, bool)> = APERTADAS.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
    for (scan, estendida) in soltar {
        manda(Ev::Tecla { scan, estendida, desce: false });
    }
    CTRL.store(false, Ordering::Relaxed);
    ALT.store(false, Ordering::Relaxed);
}

pub fn pediu_tela_cheia() -> bool {
    PEDIU_TELA_CHEIA.swap(false, Ordering::Relaxed)
}

pub fn pediu_monitor() -> bool {
    PEDIU_MONITOR.swap(false, Ordering::Relaxed)
}

pub fn janela_em_foco() -> bool {
    let alvo = JANELA.load(Ordering::Relaxed);
    alvo != 0 && unsafe { GetForegroundWindow() == HWND(alvo as *mut _) }
}
