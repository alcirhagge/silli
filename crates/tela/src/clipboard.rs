//! Área de transferência de texto, opt-in e limitada à sessão cifrada.
use std::time::Duration;

const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: *mut std::ffi::c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut std::ffi::c_void;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, data: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut std::ffi::c_void;
    fn GlobalLock(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn GlobalUnlock(memory: *mut std::ffi::c_void) -> i32;
    fn GlobalSize(memory: *mut std::ffi::c_void) -> usize;
    fn GlobalFree(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

pub fn le_texto() -> Option<String> {
    for _ in 0..5 {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                std::thread::sleep(Duration::from_millis(8));
                continue;
            }
            let h = GetClipboardData(CF_UNICODETEXT);
            let texto = if h.is_null() {
                None
            } else {
                let bytes = GlobalSize(h);
                if bytes < 2 || bytes > crate::social::MAX_CLIPBOARD * 2 + 2 || bytes % 2 != 0 {
                    None
                } else {
                    let ptr = GlobalLock(h) as *const u16;
                    if ptr.is_null() {
                        None
                    } else {
                        let n = bytes / 2;
                        let fatia = std::slice::from_raw_parts(ptr, n);
                        let fim = fatia.iter().position(|&u| u == 0).unwrap_or(n);
                        let s = String::from_utf16_lossy(&fatia[..fim]);
                        let _ = GlobalUnlock(h);
                        (s.len() <= crate::social::MAX_CLIPBOARD && !s.contains('\0')).then_some(s)
                    }
                }
            };
            let _ = CloseClipboard();
            return texto;
        }
    }
    None
}

pub fn grava_texto(texto: &str) -> bool {
    if texto.len() > crate::social::MAX_CLIPBOARD || texto.contains('\0') {
        return false;
    }
    let mut utf16: Vec<u16> = texto.encode_utf16().collect();
    utf16.push(0);
    let Some(bytes) = utf16.len().checked_mul(std::mem::size_of::<u16>()) else {
        return false;
    };
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            return false;
        }
        let ptr = GlobalLock(h) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
        let _ = GlobalUnlock(h);
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                if EmptyClipboard() == 0 {
                    let _ = CloseClipboard();
                    let _ = GlobalFree(h);
                    return false;
                }
                if SetClipboardData(CF_UNICODETEXT, h).is_null() {
                    let _ = GlobalFree(h);
                    let _ = CloseClipboard();
                    return false;
                }
                let _ = CloseClipboard();
                return true;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let _ = GlobalFree(h);
    }
    false
}

pub fn sincronizacao_habilitada() -> bool {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return false;
    };
    let p = std::path::PathBuf::from(appdata)
        .join("Silli")
        .join("clipboard-sync.txt");
    std::fs::read_to_string(p).is_ok_and(|s| s.trim() == "1")
}

pub fn salva_preferencia(habilitada: bool) -> std::io::Result<()> {
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let pasta = base.join("Silli");
    std::fs::create_dir_all(&pasta)?;
    let destino = pasta.join("clipboard-sync.txt");
    let temporario = pasta.join("clipboard-sync.txt.tmp");
    std::fs::write(&temporario, if habilitada { b"1\n" } else { b"0\n" })?;
    if let Err(e) = std::fs::rename(&temporario, &destino) {
        let _ = std::fs::remove_file(temporario);
        return Err(e);
    }
    Ok(())
}
