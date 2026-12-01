//! Diálogos nativos de arquivo do Windows.

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;

#[repr(C)]
struct OpenFileNameW {
    size: u32,
    owner: HWND,
    instance: *mut c_void,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: *mut c_void,
    template_name: *const u16,
    reserved: *mut c_void,
    reserved_value: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(info: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(info: *mut OpenFileNameW) -> i32;
}

fn caminho(salvar: bool, inicial: Option<&str>) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;
    let filtro: Vec<u16> = "Todos os arquivos\0*.*\0\0".encode_utf16().collect();
    let titulo: Vec<u16> = (if salvar {
        "Salvar arquivo recebido"
    } else {
        "Escolher arquivo para enviar"
    })
    .encode_utf16()
    .chain(Some(0))
    .collect();
    let mut file = vec![0u16; 32_768];
    if let Some(nome) = inicial {
        for (dst, src) in file.iter_mut().zip(nome.encode_utf16()) {
            *dst = src;
        }
    }
    let mut info = OpenFileNameW {
        size: std::mem::size_of::<OpenFileNameW>() as u32,
        owner: crate::win::janela_hwnd(),
        instance: std::ptr::null_mut(),
        filter: filtro.as_ptr(),
        custom_filter: std::ptr::null_mut(),
        max_custom_filter: 0,
        filter_index: 1,
        file: file.as_mut_ptr(),
        max_file: file.len() as u32,
        file_title: std::ptr::null_mut(),
        max_file_title: 0,
        initial_dir: std::ptr::null(),
        title: titulo.as_ptr(),
        flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if salvar {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        file_offset: 0,
        file_extension: 0,
        default_extension: std::ptr::null(),
        custom_data: 0,
        hook: std::ptr::null_mut(),
        template_name: std::ptr::null(),
        reserved: std::ptr::null_mut(),
        reserved_value: 0,
        flags_ex: 0,
    };
    let ok = unsafe {
        if salvar {
            GetSaveFileNameW(&mut info)
        } else {
            GetOpenFileNameW(&mut info)
        }
    };
    if ok == 0 {
        return None;
    }
    let end = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    Some(PathBuf::from(std::ffi::OsString::from_wide(&file[..end])))
}

pub fn abrir_arquivo() -> Option<PathBuf> {
    caminho(false, None)
}
pub fn salvar_como(nome: &str) -> Option<PathBuf> {
    caminho(true, Some(nome))
}
