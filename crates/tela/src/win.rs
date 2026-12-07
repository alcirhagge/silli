//! Pedaços do Windows: DPI, monitores, injeção de mouse/teclado e gancho de teclado.

use crate::entrada::Ev;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Distingue o SendInput do próprio Silli de entradas de AnyDesk, teclado virtual e acessibilidade.
const MARCA_ENTRADA_SILLI: usize = 0x5349_4C49;

fn input_tecla(scan: u16, estendida: bool, desce: bool, unicode: bool) -> INPUT {
    let mut flags = if unicode {
        KEYEVENTF_UNICODE
    } else {
        KEYEVENTF_SCANCODE
    };
    if estendida && !unicode {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !desce {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARCA_ENTRADA_SILLI,
            },
        },
    }
}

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
        Some(Retangulo {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        })
    }
}

/// Quantos monitores a placa 0 tem (os que dá pra capturar).
pub fn conta_monitores() -> u32 {
    (0..16)
        .take_while(|&i| monitor_da_saida(i).is_some())
        .count() as u32
}

// ---------------------------------------------------------------- injeção (PC acessado)

enum ComandoInjecao {
    Aplica(Ev, u16, u16),
    Encerrar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EstadoEntrada {
    Aguardando,
    Entregue,
    DesktopIndisponivel(i32),
    WindowsRecusou(u32),
    InjetorIndisponivel,
}

impl EstadoEntrada {
    pub fn texto(self) -> String {
        match self {
            Self::Aguardando => "Anfitrião aguardando mouse ou teclado".into(),
            Self::Entregue => "O Windows aceitou o último evento".into(),
            Self::DesktopIndisponivel(erro) => {
                format!("Desktop de entrada indisponível (Win32 {erro})")
            }
            Self::WindowsRecusou(0) => "O Windows recusou a entrada sem informar o motivo".into(),
            Self::WindowsRecusou(erro) => format!("O Windows recusou a entrada (Win32 {erro})"),
            Self::InjetorIndisponivel => "O anfitrião está sem mouse e teclado remotos".into(),
        }
    }
}

/// A thread de rede pode ter criado objetos do Windows que impedem SetThreadDesktop.
/// Mantém a injeção numa thread dedicada, sem janelas nem hooks, que pode seguir UAC/Winlogon.
pub struct Injetor {
    tx: mpsc::SyncSender<ComandoInjecao>,
    thread: Option<std::thread::JoinHandle<()>>,
    estado: Arc<Mutex<EstadoEntrada>>,
}

struct InjetorAtivo {
    mon: Retangulo,
    virt: Retangulo,
    teclas: HashSet<(u16, bool, bool)>, // código, estendida, unicode
    botoes: u8,
}

impl Injetor {
    pub fn novo(mon: Retangulo) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(128);
        let estado = Arc::new(Mutex::new(EstadoEntrada::Aguardando));
        let estado_thread = estado.clone();
        let thread = std::thread::Builder::new()
            .name("SilliInput".into())
            .spawn(move || {
                let mut injetor = InjetorAtivo::novo(mon);
                while let Ok(comando) = rx.recv() {
                    match comando {
                        ComandoInjecao::Aplica(ev, w, h) => {
                            if let Some(ultimo) = injetor.aplica(ev, w, h) {
                                *estado_thread.lock().unwrap() = ultimo;
                            }
                        }
                        ComandoInjecao::Encerrar => {
                            injetor.solta_tudo();
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            tx,
            thread: Some(thread),
            estado,
        })
    }

    pub fn estado(&self) -> EstadoEntrada {
        *self.estado.lock().unwrap()
    }

    pub fn aplica(&mut self, ev: Ev, img_w: u16, img_h: u16) {
        if self
            .tx
            .send(ComandoInjecao::Aplica(ev, img_w, img_h))
            .is_err()
        {
            *self.estado.lock().unwrap() = EstadoEntrada::InjetorIndisponivel;
            static AVISOU: AtomicBool = AtomicBool::new(false);
            if !AVISOU.swap(true, Ordering::Relaxed) {
                crate::registro::conexao("thread de entrada remota encerrou inesperadamente");
            }
        }
    }
}

impl Drop for Injetor {
    fn drop(&mut self) {
        let _ = self.tx.send(ComandoInjecao::Encerrar);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl InjetorAtivo {
    fn novo(mon: Retangulo) -> Self {
        let virt = unsafe {
            Retangulo {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
            }
        };
        Self {
            mon,
            virt,
            teclas: HashSet::new(),
            botoes: 0,
        }
    }

    /// Converte pixel da imagem → coordenada absoluta 0..65535 do desktop virtual inteiro.
    fn absoluto(&self, x: u16, y: u16, img_w: u16, img_h: u16) -> (i32, i32) {
        let dx = self.mon.x as f64 + x as f64 * self.mon.w as f64 / img_w.max(1) as f64;
        let dy = self.mon.y as f64 + y as f64 * self.mon.h as f64 / img_h.max(1) as f64;
        let nx = ((dx - self.virt.x as f64) * 65535.0 / (self.virt.w - 1) as f64).round();
        let ny = ((dy - self.virt.y as f64) * 65535.0 / (self.virt.h - 1) as f64).round();
        (nx.clamp(0.0, 65535.0) as i32, ny.clamp(0.0, 65535.0) as i32)
    }

    fn aplica(&mut self, ev: Ev, img_w: u16, img_h: u16) -> Option<EstadoEntrada> {
        let trocou_desktop = match crate::servico::segue_desktop() {
            Ok(trocou) => trocou,
            Err(e) => {
                static AVISOU_DESKTOP: AtomicBool = AtomicBool::new(false);
                if !AVISOU_DESKTOP.swap(true, Ordering::Relaxed) {
                    crate::registro::conexao(&format!(
                        "desktop de entrada indisponível para mouse/teclado: erro Win32 {}",
                        e.raw_os_error().unwrap_or_default()
                    ));
                }
                return Some(EstadoEntrada::DesktopIndisponivel(
                    e.raw_os_error().unwrap_or_default(),
                ));
            }
        };
        if trocou_desktop {
            crate::registro::conexao(&format!(
                "thread de entrada mudou para o desktop {}",
                crate::servico::nome_desktop()
            ));
            self.solta_tudo();
        }
        let mouse = |dx: i32, dy: i32, dados: i32, f: MOUSE_EVENT_FLAGS| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: dados as u32,
                    dwFlags: f,
                    time: 0,
                    dwExtraInfo: MARCA_ENTRADA_SILLI,
                },
            },
        };
        let entrada = match ev {
            Ev::Move { x, y } => {
                let (nx, ny) = self.absoluto(x, y, img_w, img_h);
                mouse(
                    nx,
                    ny,
                    0,
                    MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                )
            }
            Ev::MoveRel { dx, dy } => mouse(dx as i32, dy as i32, 0, MOUSEEVENTF_MOVE),
            Ev::Botao { botao, desce } => {
                if botao > 2 {
                    return None;
                }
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
                let vertical =
                    (dy != 0).then(|| envia(&[mouse(0, 0, dy as i32, MOUSEEVENTF_WHEEL)]));
                if dx == 0 {
                    return vertical;
                }
                mouse(0, 0, dx as i32, MOUSEEVENTF_HWHEEL)
            }
            Ev::Tecla {
                scan,
                estendida,
                desce,
            } => input_tecla(scan, estendida, desce, false),
            Ev::Texto { utf16, desce } => input_tecla(utf16, false, desce, true),
            Ev::Controle { .. } | Ev::Manete { .. } => return None,
        };
        let estado = envia(&[entrada]);
        if estado == EstadoEntrada::Entregue {
            match ev {
                Ev::Botao { botao, desce } if botao < 3 => {
                    if desce {
                        self.botoes |= 1 << botao;
                    } else {
                        self.botoes &= !(1 << botao);
                    }
                }
                Ev::Tecla {
                    scan,
                    estendida,
                    desce,
                } => self.registra_tecla(scan, estendida, false, desce),
                Ev::Texto { utf16, desce } => self.registra_tecla(utf16, false, true, desce),
                _ => {}
            }
        }
        Some(estado)
    }

    fn registra_tecla(&mut self, codigo: u16, estendida: bool, unicode: bool, desce: bool) {
        if desce {
            self.teclas.insert((codigo, estendida, unicode));
        } else {
            self.teclas.remove(&(codigo, estendida, unicode));
        }
    }

    fn solta_tudo(&mut self) {
        if crate::servico::segue_desktop().is_err() {
            return;
        }
        let mut entradas = Vec::with_capacity(self.teclas.len() + 3);
        entradas.extend(
            self.teclas
                .drain()
                .map(|(codigo, estendida, unicode)| input_tecla(codigo, estendida, false, unicode)),
        );
        for botao in 0..3 {
            if self.botoes & (1 << botao) == 0 {
                continue;
            }
            let flags = match botao {
                0 => MOUSEEVENTF_LEFTUP,
                1 => MOUSEEVENTF_RIGHTUP,
                _ => MOUSEEVENTF_MIDDLEUP,
            };
            entradas.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: MARCA_ENTRADA_SILLI,
                    },
                },
            });
        }
        self.botoes = 0;
        if !entradas.is_empty() {
            let _ = envia(&entradas);
        }
    }
}

fn envia(i: &[INPUT]) -> EstadoEntrada {
    unsafe {
        use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS};
        SetLastError(ERROR_SUCCESS);
        let enviados = SendInput(i, std::mem::size_of::<INPUT>() as i32);
        if enviados != i.len() as u32 {
            let erro = GetLastError().0;
            static AVISOU: AtomicBool = AtomicBool::new(false);
            if !AVISOU.swap(true, Ordering::Relaxed) {
                crate::registro::conexao(&format!("SendInput não entregou todos os eventos remotos ({enviados}/{}); erro Win32 {erro}, desktop {}", i.len(), crate::servico::nome_desktop()));
            }
            return EstadoEntrada::WindowsRecusou(erro);
        }
    }
    EstadoEntrada::Entregue
}

// ---------------------------------------------------------------- gancho de teclado (quem vê)

static JANELA: AtomicIsize = AtomicIsize::new(0);
static PROC_ORIGINAL: AtomicIsize = AtomicIsize::new(0);
static UNICODE_PENDENTE: AtomicU32 = AtomicU32::new(0);
static CAPTURA: AtomicBool = AtomicBool::new(false);
static SAIDA: Mutex<Option<mpsc::Sender<Ev>>> = Mutex::new(None);
static APERTADAS: Mutex<Vec<TeclaPresa>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TeclaPresa {
    Fisica(u16, bool),
    Unicode(u16),
}

impl TeclaPresa {
    fn evento(self, desce: bool) -> Ev {
        match self {
            Self::Fisica(scan, estendida) => Ev::Tecla {
                scan,
                estendida,
                desce,
            },
            Self::Unicode(utf16) => Ev::Texto { utf16, desce },
        }
    }
}

fn entrada_propria(k: &KBDLLHOOKSTRUCT) -> bool {
    (k.flags & LLKHF_INJECTED).0 != 0 && k.dwExtraInfo == MARCA_ENTRADA_SILLI
}

fn normaliza_tecla(k: &KBDLLHOOKSTRUCT) -> Option<TeclaPresa> {
    if entrada_propria(k) {
        return None;
    }
    if k.vkCode == VK_PACKET.0 as u32 {
        return u16::try_from(k.scanCode).ok().map(TeclaPresa::Unicode);
    }
    let scan = if k.scanCode == 0 {
        unsafe { MapVirtualKeyW(k.vkCode, MAPVK_VK_TO_VSC_EX) }
    } else {
        k.scanCode
    };
    let estendida = (k.flags & LLKHF_EXTENDED).0 != 0
        || scan >> 8 == 0xE0
        || (k.scanCode == 0
            && matches!(k.vkCode, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5));
    let scan = (scan & 0xFF) as u16;
    (scan != 0).then_some(TeclaPresa::Fisica(scan, estendida))
}

fn eh_tecla_morta(msg: u32) -> bool {
    matches!(msg, WM_DEADCHAR | WM_SYSDEADCHAR)
}

static ACORDA: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static PEDIU_TELA_CHEIA: AtomicBool = AtomicBool::new(false);
static PEDIU_MONITOR: AtomicBool = AtomicBool::new(false);
static PEDIU_CAPTURA_MOUSE: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);
/// Tecla de atalho engolida na descida: a subida dela também não vai pro outro lado.
static ENGOLIDA: AtomicU32 = AtomicU32::new(0);

const VK_ENTER: u32 = 0x0D;
const VK_M: u32 = 0x4D;
const VK_L: u32 = 0x4C;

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
            return;
        }
    }
    // The headless host has no keyboard hook/logger thread of its own.
    crate::registro::conexao(&format!("entrada: {s}"));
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
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0) as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}Z",
        (ms / 3_600_000) % 24,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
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
            if std::fs::metadata(&p)
                .map(|m| m.len() > 512 * 1024)
                .unwrap_or(false)
            {
                let _ = std::fs::remove_file(&p);
            }
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
            {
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

fn processa_tecla(k: &KBDLLHOOKSTRUCT, desce: bool) -> bool {
    let Some(tecla) = normaliza_tecla(k) else {
        return false;
    };
    match k.vkCode {
        0xA2 | 0xA3 | 0x11 => CTRL.store(desce, Ordering::Relaxed),
        0xA4 | 0xA5 | 0x12 => ALT.store(desce, Ordering::Relaxed),
        _ => {}
    }
    let atalho = CTRL.load(Ordering::Relaxed) && ALT.load(Ordering::Relaxed);
    if desce && atalho && matches!(k.vkCode, VK_ENTER | VK_M | VK_L) {
        match k.vkCode {
            VK_ENTER => PEDIU_TELA_CHEIA.store(true, Ordering::Relaxed),
            VK_M => PEDIU_MONITOR.store(true, Ordering::Relaxed),
            VK_L => PEDIU_CAPTURA_MOUSE.store(true, Ordering::Relaxed),
            _ => unreachable!(),
        }
        ENGOLIDA.store(k.vkCode, Ordering::Relaxed);
        if let Some(a) = ACORDA.get() {
            a();
        }
        return true;
    }
    if !desce && ENGOLIDA.load(Ordering::Relaxed) == k.vkCode {
        ENGOLIDA.store(0, Ordering::Relaxed);
        return true;
    }
    if let Ok(mut apertadas) = APERTADAS.lock() {
        apertadas.retain(|&t| t != tecla);
        if desce {
            apertadas.push(tecla);
        }
    }
    manda(tecla.evento(desce));
    true
}

/// Se o gancho global for removido pelo Windows, as mensagens da própria janela ainda encaminham
/// teclas comuns. O gancho consome suas teclas antes deste caminho, evitando eventos duplicados.
unsafe extern "system" fn proc_janela(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if CAPTURA.load(Ordering::Relaxed)
        && janela_em_foco()
        && GetMessageExtraInfo().0 as usize != MARCA_ENTRADA_SILLI
    {
        if eh_tecla_morta(msg) {
            return LRESULT(0);
        }
        match msg {
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                let desce = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
                if wparam.0 as u32 == VK_PACKET.0 as u32 {
                    if desce {
                        UNICODE_PENDENTE.fetch_add(1, Ordering::Relaxed);
                    }
                    return LRESULT(0);
                }
                let k = KBDLLHOOKSTRUCT {
                    vkCode: wparam.0 as u32,
                    scanCode: ((lparam.0 as usize >> 16) & 0xFF) as u32,
                    flags: if lparam.0 as usize & (1 << 24) != 0 {
                        LLKHF_EXTENDED
                    } else {
                        KBDLLHOOKSTRUCT_FLAGS(0)
                    },
                    ..Default::default()
                };
                if processa_tecla(&k, desce) {
                    static AVISOU_FALLBACK: AtomicBool = AtomicBool::new(false);
                    if !AVISOU_FALLBACK.swap(true, Ordering::Relaxed) {
                        diag("teclado: caminho de mensagens da janela ativado".into());
                    }
                    return LRESULT(0);
                }
            }
            WM_CHAR => {
                if UNICODE_PENDENTE.load(Ordering::Relaxed) > 0 {
                    UNICODE_PENDENTE.fetch_sub(1, Ordering::Relaxed);
                    manda(Ev::Texto {
                        utf16: wparam.0 as u16,
                        desce: true,
                    });
                    manda(Ev::Texto {
                        utf16: wparam.0 as u16,
                        desce: false,
                    });
                }
                return LRESULT(0); // O WM_CHAR de uma tecla física já encaminhada não duplica texto.
            }
            WM_SYSCHAR => return LRESULT(0),
            _ => {}
        }
    }
    let original = PROC_ORIGINAL.load(Ordering::Relaxed);
    if original == 0 {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    } else {
        CallWindowProcW(
            Some(std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(original)),
            hwnd,
            msg,
            wparam,
            lparam,
        )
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
            let propria = entrada_propria(k);
            let desce = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let decisao = if propria {
                "PASSOU (entrada do próprio Silli; evita reenvio)".to_string()
            } else if !janela_em_foco() {
                format!("PASSOU (em foco: janela {fg:#x}, Silli é {alvo:#x})")
            } else {
                "capturada".to_string()
            };
            diag(format!(
                "{} {} → {decisao}",
                nome_vk(k.vkCode),
                if desce { "desce" } else { "sobe" }
            ));
        }
    }
    if code == HC_ACTION as i32 && CAPTURA.load(Ordering::Relaxed) {
        let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let alvo = JANELA.load(Ordering::Relaxed);
        if alvo != 0 && janela_em_foco() && !entrada_propria(k) {
            let msg = wparam.0 as u32;
            let desce = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            if processa_tecla(k, desce) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Instala o gancho numa THREAD SÓ DELE, com laço de mensagens próprio e prioridade alta.
///
/// Por quê: o Windows chama o gancho pela fila de mensagens da thread que o instalou e, se ele
/// demora (padrão ~300 ms – 1 s), REMOVE o gancho em silêncio. Na thread da janela — que sobe 60
/// imagens 1080p/s pra placa de vídeo — isso acontecia e o teclado "parava de funcionar" (05/11).
pub fn instala_gancho(
    saida: mpsc::Sender<Ev>,
    acorda: impl Fn() + Send + Sync + 'static,
) -> Result<(), String> {
    *SAIDA.lock().unwrap() = Some(saida);
    let _ = ACORDA.set(Box::new(acorda));
    liga_diagnostico();
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("gancho-teclado".into())
        .spawn(move || unsafe {
            use windows::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
            };
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let instala = || {
                GetModuleHandleW(None)
                    .map_err(|e| e.to_string())
                    .and_then(|m| {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), Some(m.into()), 0)
                            .map_err(|e| e.to_string())
                    })
            };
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
                            manda(Ev::Botao {
                                botao: i,
                                desce: false,
                            });
                        }
                    }
                    if teclas > 0 || b != 0 {
                        diag(format!(
                            "perdeu o foco: soltei {teclas} tecla(s) e {} botão(ões) no outro PC",
                            b.count_ones()
                        ));
                    }
                }
                tinha = foco;
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

pub fn define_janela(hwnd: isize) {
    let anterior = JANELA.swap(hwnd, Ordering::Relaxed);
    if anterior == hwnd {
        return;
    }
    unsafe {
        let original = PROC_ORIGINAL.swap(0, Ordering::Relaxed);
        if anterior != 0 && original != 0 && IsWindow(Some(HWND(anterior as *mut _))).as_bool() {
            SetWindowLongPtrW(HWND(anterior as *mut _), GWLP_WNDPROC, original);
        }
        if hwnd != 0 {
            let original = SetWindowLongPtrW(
                HWND(hwnd as *mut _),
                GWLP_WNDPROC,
                proc_janela as *const () as isize,
            );
            PROC_ORIGINAL.store(original, Ordering::Relaxed);
            if original == 0 {
                diag("não instalou o caminho de mensagens do teclado".into());
            }
        }
    }
}

pub fn janela_hwnd() -> HWND {
    HWND(JANELA.load(Ordering::Relaxed) as *mut _)
}

/// Liga/desliga a captura de teclado (só com sessão ativa).
pub fn captura(ativa: bool) {
    CAPTURA.store(ativa, Ordering::Relaxed);
}

/// Solta no outro lado tudo que estava apertado (ao perder o foco), pra nada ficar "preso".
pub fn solta_tudo() {
    let soltar: Vec<TeclaPresa> = APERTADAS
        .lock()
        .map(|mut a| std::mem::take(&mut *a))
        .unwrap_or_default();
    for tecla in soltar {
        manda(tecla.evento(false));
    }
    CTRL.store(false, Ordering::Relaxed);
    ALT.store(false, Ordering::Relaxed);
    UNICODE_PENDENTE.store(0, Ordering::Relaxed);
}

pub fn pediu_tela_cheia() -> bool {
    PEDIU_TELA_CHEIA.swap(false, Ordering::Relaxed)
}

pub fn pediu_monitor() -> bool {
    PEDIU_MONITOR.swap(false, Ordering::Relaxed)
}

pub fn pediu_captura_mouse() -> bool {
    PEDIU_CAPTURA_MOUSE.swap(false, Ordering::Relaxed)
}

/// Opção "Efeitos de animação" do Windows. Na dúvida, ligada.
pub fn animacoes_ligadas() -> bool {
    let mut ligadas = windows::core::BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut ligadas as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ligadas.as_bool()
}

pub fn janela_em_foco() -> bool {
    let alvo = JANELA.load(Ordering::Relaxed);
    if alvo == 0 {
        return false;
    }
    unsafe {
        let alvo = HWND(alvo as *mut _);
        let foco = GetForegroundWindow();
        foco == alvo
            || (!foco.0.is_null() && GetAncestor(foco, GA_ROOT) == GetAncestor(alvo, GA_ROOT))
    }
}

#[cfg(test)]
mod testes_teclado {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn entradas_externas_sem_scan_sao_mapeadas_e_as_proprias_nao_recirculam() {
        let mut k = KBDLLHOOKSTRUCT {
            vkCode: 0x41,
            scanCode: 0,
            flags: LLKHF_INJECTED,
            ..Default::default()
        };
        assert_eq!(normaliza_tecla(&k), Some(TeclaPresa::Fisica(0x1E, false)));
        k.dwExtraInfo = MARCA_ENTRADA_SILLI;
        assert_eq!(normaliza_tecla(&k), None);
        k.dwExtraInfo = 0;
        k.vkCode = 0x27; // Seta direita: mapeamento inclui prefixo E0.
        assert_eq!(normaliza_tecla(&k), Some(TeclaPresa::Fisica(0x4D, true)));
        k.vkCode = VK_PACKET.0 as u32;
        k.scanCode = 0x00E7;
        assert_eq!(normaliza_tecla(&k), Some(TeclaPresa::Unicode(0x00E7)));
        assert_eq!(
            TeclaPresa::Unicode(0x00E7).evento(false),
            Ev::Texto {
                utf16: 0x00E7,
                desce: false
            }
        );
    }

    #[test]
    fn injecao_marca_origem_e_preserva_unicode_e_estendidas() {
        unsafe {
            let physical = input_tecla(0x4D, true, false, false).Anonymous.ki;
            assert_eq!(physical.dwExtraInfo, MARCA_ENTRADA_SILLI);
            assert!(physical
                .dwFlags
                .contains(KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP));
            let unicode = input_tecla(0x00E7, false, true, true).Anonymous.ki;
            assert_eq!(unicode.wVk, VIRTUAL_KEY(0));
            assert_eq!(unicode.wScan, 0x00E7);
            assert_eq!(unicode.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(unicode.dwExtraInfo, MARCA_ENTRADA_SILLI);
        }
    }

    #[test]
    fn acentos_mortos_sao_considerados_texto_da_sessao() {
        assert!(eh_tecla_morta(WM_DEADCHAR));
        assert!(eh_tecla_morta(WM_SYSDEADCHAR));
        assert!(!eh_tecla_morta(WM_CHAR));
    }

    #[test]
    fn acento_agudo_e_e_sao_encaminhados_sem_atalho_local() {
        CTRL.store(false, Ordering::Relaxed);
        ALT.store(false, Ordering::Relaxed);
        ENGOLIDA.store(0, Ordering::Relaxed);
        PEDIU_TELA_CHEIA.store(false, Ordering::Relaxed);
        PEDIU_MONITOR.store(false, Ordering::Relaxed);
        PEDIU_CAPTURA_MOUSE.store(false, Ordering::Relaxed);
        APERTADAS.lock().unwrap().clear();
        let (tx, rx) = mpsc::channel();
        *SAIDA.lock().unwrap() = Some(tx);

        for (vk, scan) in [(0xDE, 0x28), (0x45, 0x12)] {
            // ´ seguido de E no ABNT2.
            let k = KBDLLHOOKSTRUCT {
                vkCode: vk,
                scanCode: scan,
                ..Default::default()
            };
            assert!(processa_tecla(&k, true));
            assert!(processa_tecla(&k, false));
        }

        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                Ev::Tecla {
                    scan: 0x28,
                    estendida: false,
                    desce: true
                },
                Ev::Tecla {
                    scan: 0x28,
                    estendida: false,
                    desce: false
                },
                Ev::Tecla {
                    scan: 0x12,
                    estendida: false,
                    desce: true
                },
                Ev::Tecla {
                    scan: 0x12,
                    estendida: false,
                    desce: false
                },
            ]
        );
        assert!(!PEDIU_TELA_CHEIA.load(Ordering::Relaxed));
        assert!(!PEDIU_MONITOR.load(Ordering::Relaxed));
        assert!(!PEDIU_CAPTURA_MOUSE.load(Ordering::Relaxed));
        APERTADAS.lock().unwrap().clear();
        *SAIDA.lock().unwrap() = None;
    }

    fn pump(rx: &mpsc::Receiver<Ev>, count: usize, timeout: Duration) -> Vec<Ev> {
        let mut received = Vec::new();
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline && received.len() < count {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Ok(event) = rx.try_recv() {
                received.push(event);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        received
    }

    /// Regressão do UAC: a thread que troca de desktop precisa continuar autorizada a injetar.
    /// Parte de um desktop isolado (nunca exibido) e volta ao ativo pelo mesmo código usado no
    /// UAC/Winlogon. O evento é um movimento de zero pixel: não clica nem muda o foco.
    #[test]
    fn entrada_continua_aceita_depois_de_trocar_de_desktop() {
        use std::ffi::c_void;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn CreateDesktopW(
                nome: *const u16,
                dispositivo: *const u16,
                modo: *const c_void,
                flags: u32,
                acesso: u32,
                seguranca: *const c_void,
            ) -> isize;
            fn SetThreadDesktop(desktop: isize) -> i32;
            fn CloseDesktop(desktop: isize) -> i32;
        }
        const GENERIC_ALL: u32 = 0x1000_0000;
        let nome: Vec<u16> = format!("SilliTeste{}", std::process::id())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let nulo = std::ptr::null::<c_void>();
        let isolado =
            unsafe { CreateDesktopW(nome.as_ptr(), nulo.cast(), nulo, 0, GENERIC_ALL, nulo) };
        assert_ne!(isolado, 0, "não criou o desktop de teste");
        let resultado = std::thread::spawn(move || {
            assert_ne!(unsafe { SetThreadDesktop(isolado) }, 0);
            let trocou = crate::servico::segue_desktop().expect("desktop ativo inacessível");
            let movimento = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_MOVE,
                        dwExtraInfo: MARCA_ENTRADA_SILLI,
                        ..Default::default()
                    },
                },
            };
            (trocou, envia(&[movimento]).texto())
        })
        .join();
        unsafe {
            let _ = CloseDesktop(isolado);
        }
        let (trocou, estado) = resultado.expect("a thread de teste falhou");
        assert!(trocou, "a thread deveria ter saído do desktop de teste");
        assert_eq!(estado, EstadoEntrada::Entregue.texto());
    }

    #[test]
    #[ignore = "abre uma janela própria e testa SendInput; exige foco no teste"]
    fn janela_e_gancho_encaminham_teclas_reais_sem_duplicar() {
        use windows::core::w;
        unsafe {
            let old_focus = GetForegroundWindow();
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Silli - teste do teclado (nao digite durante o teste)"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                260,
                260,
                720,
                160,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap().into()),
                None,
            )
            .unwrap();
            struct WindowGuard(HWND, HWND);
            impl Drop for WindowGuard {
                fn drop(&mut self) {
                    captura(false);
                    solta_tudo();
                    define_janela(0);
                    unsafe {
                        let _ = DestroyWindow(self.0);
                        let _ = SetForegroundWindow(self.1);
                    }
                }
            }
            let _guard = WindowGuard(hwnd, old_focus);
            let _ = SetForegroundWindow(hwnd);
            let (tx, rx) = mpsc::channel();
            *SAIDA.lock().unwrap() = Some(tx.clone());
            define_janela(hwnd.0 as isize);
            let deadline = Instant::now() + Duration::from_secs(5);
            while !janela_em_foco() && Instant::now() < deadline {
                pump(&rx, 1, Duration::from_millis(20));
            }
            assert!(
                janela_em_foco(),
                "clique na janela de teste para dar foco e repita o teste"
            );
            captura(true);
            for acento in [0x00B4u16, 0x005E, 0x0060, 0x007E, 0x00A8] {
                let _ = PostMessageW(Some(hwnd), WM_DEADCHAR, WPARAM(acento as usize), LPARAM(0));
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_SYSDEADCHAR,
                    WPARAM(acento as usize),
                    LPARAM(0),
                );
            }
            let _ = pump(&rx, 1, Duration::from_millis(50));
            assert!(
                rx.try_recv().is_err(),
                "acento morto não deve ir para a janela local"
            );
            assert!(
                IsWindow(Some(hwnd)).as_bool(),
                "compor ´, ^, `, ~ ou ¨ não pode fechar a janela local"
            );
            let external = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0x41),
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0x41),
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
            ];
            assert_eq!(SendInput(&external, std::mem::size_of::<INPUT>() as i32), 2);
            let expected = vec![
                Ev::Tecla {
                    scan: 0x1E,
                    estendida: false,
                    desce: true,
                },
                Ev::Tecla {
                    scan: 0x1E,
                    estendida: false,
                    desce: false,
                },
            ];
            assert_eq!(
                pump(&rx, 2, Duration::from_secs(1)),
                expected,
                "caminho nativo da janela"
            );
            let external_scan = |scan: u16, desce: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: scan,
                        dwFlags: if desce {
                            KEYEVENTF_SCANCODE
                        } else {
                            KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
                        },
                        ..Default::default()
                    },
                },
            };
            let acute_e = [
                external_scan(0x28, true),
                external_scan(0x28, false),
                external_scan(0x12, true),
                external_scan(0x12, false),
            ];
            assert_eq!(SendInput(&acute_e, std::mem::size_of::<INPUT>() as i32), 4);
            assert_eq!(
                pump(&rx, 4, Duration::from_secs(1)),
                vec![
                    Ev::Tecla {
                        scan: 0x28,
                        estendida: false,
                        desce: true
                    },
                    Ev::Tecla {
                        scan: 0x28,
                        estendida: false,
                        desce: false
                    },
                    Ev::Tecla {
                        scan: 0x12,
                        estendida: false,
                        desce: true
                    },
                    Ev::Tecla {
                        scan: 0x12,
                        estendida: false,
                        desce: false
                    },
                ],
                "fallback da janela com ´ + E"
            );
            assert!(
                IsWindow(Some(hwnd)).as_bool(),
                "o acento e o E não podem fechar a janela local"
            );
            instala_gancho(tx, || {}).unwrap();
            assert_eq!(SendInput(&external, std::mem::size_of::<INPUT>() as i32), 2);
            assert_eq!(
                pump(&rx, 2, Duration::from_secs(1)),
                expected,
                "gancho global"
            );
            assert!(
                pump(&rx, 1, Duration::from_millis(100)).is_empty(),
                "não duplicar via janela"
            );
            assert_eq!(SendInput(&acute_e, std::mem::size_of::<INPUT>() as i32), 4);
            assert_eq!(
                pump(&rx, 4, Duration::from_secs(1)),
                vec![
                    Ev::Tecla {
                        scan: 0x28,
                        estendida: false,
                        desce: true
                    },
                    Ev::Tecla {
                        scan: 0x28,
                        estendida: false,
                        desce: false
                    },
                    Ev::Tecla {
                        scan: 0x12,
                        estendida: false,
                        desce: true
                    },
                    Ev::Tecla {
                        scan: 0x12,
                        estendida: false,
                        desce: false
                    },
                ],
                "gancho global com ´ + E"
            );
            assert!(
                IsWindow(Some(hwnd)).as_bool(),
                "´ + E não pode fechar a janela local"
            );
            let own = [
                input_tecla(0x1E, false, true, false),
                input_tecla(0x1E, false, false, false),
            ];
            assert_eq!(SendInput(&own, std::mem::size_of::<INPUT>() as i32), 2);
            assert!(
                pump(&rx, 1, Duration::from_millis(100)).is_empty(),
                "SendInput do Silli não recircula"
            );
            let mut text = [
                input_tecla(0x00E7, false, true, true),
                input_tecla(0x00E7, false, false, true),
            ];
            text[0].Anonymous.ki.dwExtraInfo = 0;
            text[1].Anonymous.ki.dwExtraInfo = 0;
            assert_eq!(SendInput(&text, std::mem::size_of::<INPUT>() as i32), 2);
            assert_eq!(
                pump(&rx, 2, Duration::from_secs(1)),
                vec![
                    Ev::Texto {
                        utf16: 0x00E7,
                        desce: true
                    },
                    Ev::Texto {
                        utf16: 0x00E7,
                        desce: false
                    }
                ]
            );
            eprintln!(
                "Teclado: janela, gancho, Unicode e filtro contra reenvio confirmados no Windows."
            );
        }
    }
}
