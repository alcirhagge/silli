//! Verifica e baixa atualizações HTTPS assinadas para o instalador Windows.
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::path::PathBuf;

const HOST: &str = "darkrevove.cloud";
const MANIFEST_PATH: &str = "/silli/update-v2.manifest";
const MAX_MANIFEST: usize = 4096;
const MAX_INSTALADOR: u64 = 250 * 1024 * 1024;
const CHAVE_PUBLICA_RELEASE: [u8; 32] = [
    0xf0, 0x6a, 0x1e, 0xb1, 0x03, 0x44, 0x46, 0xb7, 0x28, 0x0e, 0xaf, 0x7b, 0x8e, 0xca, 0x2f, 0x8f,
    0x82, 0x02, 0x18, 0xdb, 0x42, 0x84, 0x61, 0xa8, 0xa5, 0x39, 0x07, 0xc9, 0x59, 0xcb, 0x90, 0x65,
];

pub const BUILD_ATUAL: u32 = 27;

#[derive(Clone, Debug)]
pub struct Release {
    pub versao: String,
    pub build: u32,
    pub tamanho: u64,
    pub sha256: [u8; 32],
    pub instalador: String,
}

#[derive(Clone, Debug)]
pub enum EventoAtualizacao {
    Verificado(Result<Option<Release>, String>),
    Baixado(Result<PathBuf, String>),
}

fn parse_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn canonical(versao: &str, build: u32, tamanho: u64, hash: &str, instalador: &str) -> String {
    format!("SILLI-UPDATE-1\nversion={versao}\nbuild={build}\nsize={tamanho}\nsha256={hash}\ninstaller={instalador}\n")
}

fn versao(v: &str) -> Option<[u32; 3]> {
    let mut it = v.split('.');
    let partes = [
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ];
    if it.next().is_some() {
        return None;
    }
    Some(partes)
}

fn valida_nome(nome: &str) -> bool {
    nome.len() <= 120
        && nome.ends_with(".exe")
        && nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !nome.contains("..")
}

fn verifica_manifesto(
    txt: &str,
    chave: &[u8; 32],
    versao_atual: &str,
    build_atual: u32,
) -> Result<Option<Release>, String> {
    if txt.len() > MAX_MANIFEST || !txt.is_ascii() {
        return Err("manifesto de atualização inválido".into());
    }
    let mut campos = std::collections::BTreeMap::new();
    let mut linhas = txt.lines();
    if linhas.next() != Some("SILLI-UPDATE-1") {
        return Err("versão do manifesto não reconhecida".into());
    }
    for linha in linhas {
        let Some((k, v)) = linha.split_once('=') else {
            return Err("campo inválido no manifesto".into());
        };
        if campos.insert(k, v).is_some() {
            return Err("campo duplicado no manifesto".into());
        }
    }
    if campos.len() != 6 {
        return Err("manifesto incompleto".into());
    }
    let v = *campos.get("version").ok_or("versão ausente")?;
    let b: u32 = campos
        .get("build")
        .ok_or("build ausente")?
        .parse()
        .map_err(|_| "build inválida")?;
    let tamanho: u64 = campos
        .get("size")
        .ok_or("tamanho ausente")?
        .parse()
        .map_err(|_| "tamanho inválido")?;
    let hash_txt = *campos.get("sha256").ok_or("hash ausente")?;
    let hash = parse_hex::<32>(hash_txt).ok_or("hash SHA-256 inválido")?;
    let nome = *campos.get("installer").ok_or("instalador ausente")?;
    if !valida_nome(nome) || tamanho == 0 || tamanho > MAX_INSTALADOR {
        return Err("instalador fora dos limites aceitos".into());
    }
    let assinatura = parse_hex::<64>(campos.get("signature").ok_or("assinatura ausente")?)
        .ok_or("assinatura inválida")?;
    let corpo = canonical(v, b, tamanho, hash_txt, nome);
    let chave =
        VerifyingKey::from_bytes(chave).map_err(|_| "chave pública de atualização inválida")?;
    chave
        .verify_strict(corpo.as_bytes(), &Signature::from_bytes(&assinatura))
        .map_err(|_| "a assinatura do manifesto não confere".to_string())?;

    let nova = versao(v).ok_or("versão inválida")?;
    let atual = versao(versao_atual).ok_or("versão local inválida")?;
    if nova < atual || (nova == atual && b <= build_atual) {
        return Ok(None);
    }
    Ok(Some(Release {
        versao: v.to_owned(),
        build: b,
        tamanho,
        sha256: hash,
        instalador: nome.to_owned(),
    }))
}

pub fn verifica() -> Result<Option<Release>, String> {
    let mut bytes = Vec::new();
    let consulta = u64::from_le_bytes(crate::config::aleatorio::<8>());
    let caminho = format!("{MANIFEST_PATH}?v={consulta:016x}");
    get(&caminho, MAX_MANIFEST as u64, &mut |b| {
        bytes.extend_from_slice(b);
        Ok(())
    })
    .map_err(|e| format!("não conseguiu consultar darkrevove.cloud: {e}"))?;
    let texto = std::str::from_utf8(&bytes).map_err(|_| "manifesto não está em UTF-8")?;
    verifica_manifesto(
        texto,
        &CHAVE_PUBLICA_RELEASE,
        env!("CARGO_PKG_VERSION"),
        BUILD_ATUAL,
    )
}

pub fn baixa(release: &Release) -> Result<PathBuf, String> {
    let id = u32::from_le_bytes(crate::config::aleatorio::<4>());
    let pasta = std::env::temp_dir().join(format!("SilliUpdate-{id:08x}"));
    std::fs::create_dir(&pasta).map_err(|e| format!("não criou a pasta temporária: {e}"))?;
    let destino = pasta.join(&release.instalador);
    let resultado = (|| {
        let mut arquivo = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destino)
            .map_err(|e| format!("não criou o arquivo temporário: {e}"))?;
        let mut hash = Sha256::new();
        let path = format!("/silli/releases/{}", release.instalador);
        let tamanho = get(&path, release.tamanho, &mut |b| {
            arquivo.write_all(b)?;
            hash.update(b);
            Ok(())
        })
        .map_err(|e| format!("falha no download: {e}"))? as u64;
        arquivo
            .sync_all()
            .map_err(|e| format!("não gravou o instalador: {e}"))?;
        let hash: [u8; 32] = hash.finalize().into();
        if tamanho != release.tamanho || hash != release.sha256 {
            return Err(
                "o instalador baixado não passou na verificação de tamanho e SHA-256".into(),
            );
        }
        Ok(destino.clone())
    })();
    if resultado.is_err() {
        let _ = std::fs::remove_dir_all(&pasta);
    }
    resultado
}

pub fn abre_instalador(path: &std::path::Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let caminho: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let resultado = unsafe {
        ShellExecuteW(
            Some(HWND::default()),
            w!("runas"),
            PCWSTR(caminho.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if resultado.0 as isize <= 32 {
        Err(io::Error::other("o Windows não abriu o instalador elevado"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn get(
    path: &str,
    limite: u64,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<usize> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    type Internet = *mut c_void;
    const ACCESS_AUTO_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const QUERY_STATUS_CODE: u32 = 19 | 0x2000_0000;
    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access: u32,
            proxy: *const u16,
            bypass: *const u16,
            flags: u32,
        ) -> Internet;
        fn WinHttpConnect(
            session: Internet,
            server: *const u16,
            port: u16,
            reserved: u32,
        ) -> Internet;
        fn WinHttpOpenRequest(
            conn: Internet,
            verb: *const u16,
            object: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept: *const *const u16,
            flags: u32,
        ) -> Internet;
        fn WinHttpSetTimeouts(
            session: Internet,
            resolve: i32,
            connect: i32,
            send: i32,
            receive: i32,
        ) -> i32;
        fn WinHttpSendRequest(
            req: Internet,
            headers: *const u16,
            headers_len: u32,
            body: *mut c_void,
            body_len: u32,
            total: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(req: Internet, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            req: Internet,
            info: u32,
            name: *const u16,
            buffer: *mut c_void,
            len: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(req: Internet, available: *mut u32) -> i32;
        fn WinHttpReadData(req: Internet, buffer: *mut c_void, to_read: u32, read: *mut u32)
            -> i32;
        fn WinHttpCloseHandle(handle: Internet) -> i32;
    }
    struct H(Internet);
    impl Drop for H {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }
    fn falha() -> io::Error {
        io::Error::last_os_error()
    }
    unsafe {
        let agent = wide("SilliUpdater/0.1");
        let session = WinHttpOpen(
            agent.as_ptr(),
            ACCESS_AUTO_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err(falha());
        }
        let session = H(session);
        if WinHttpSetTimeouts(session.0, 5000, 8000, 8000, 20000) == 0 {
            return Err(falha());
        }
        let host = wide(HOST);
        let conn = WinHttpConnect(session.0, host.as_ptr(), 443, 0);
        if conn.is_null() {
            return Err(falha());
        }
        let conn = H(conn);
        let get = wide("GET");
        let path = wide(path);
        let request = WinHttpOpenRequest(
            conn.0,
            get.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            FLAG_SECURE,
        );
        if request.is_null() {
            return Err(falha());
        }
        let request = H(request);
        if WinHttpSendRequest(
            request.0,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            0,
            0,
        ) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return Err(falha());
        }
        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE,
            std::ptr::null(),
            &mut status as *mut _ as *mut c_void,
            &mut status_len,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(falha());
        }
        if status != 200 {
            return Err(io::Error::other(format!(
                "servidor respondeu HTTP {status}"
            )));
        }
        let mut total = 0usize;
        loop {
            let mut available = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return Err(falha());
            }
            if available == 0 {
                break;
            }
            let mut buf = vec![0u8; (available as usize).min(64 * 1024)];
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read,
            ) == 0
            {
                return Err(falha());
            }
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as usize);
            if total as u64 > limite {
                return Err(io::Error::other("resposta maior que o limite permitido"));
            }
            sink(&buf[..read as usize])?;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn manifesto(chave: &SigningKey) -> String {
        let hash = "11".repeat(32);
        let corpo = canonical("0.2.0", 1, 12345, &hash, "Silli-Setup-Test.exe");
        let assinatura = chave
            .sign(corpo.as_bytes())
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        format!("{corpo}signature={assinatura}\n")
    }

    #[test]
    fn manifesto_assinado_valida_e_detecta_alteracoes() {
        let chave = SigningKey::from_bytes(&[7; 32]);
        let txt = manifesto(&chave);
        let release = verifica_manifesto(&txt, &chave.verifying_key().to_bytes(), "0.1.0", 12)
            .unwrap()
            .unwrap();
        assert_eq!(release.instalador, "Silli-Setup-Test.exe");
        assert!(verifica_manifesto(
            &txt.replace("size=12345", "size=12346"),
            &chave.verifying_key().to_bytes(),
            "0.1.0",
            12
        )
        .is_err());
        assert!(verifica_manifesto(&txt, &[0; 32], "0.1.0", 12).is_err());
    }

    #[test]
    fn manifesto_recusa_downgrade_e_nome_com_caminho() {
        let chave = SigningKey::from_bytes(&[7; 32]);
        let txt = manifesto(&chave);
        assert!(
            verifica_manifesto(&txt, &chave.verifying_key().to_bytes(), "0.2.0", 1)
                .unwrap()
                .is_none()
        );
        assert!(!valida_nome("../silli.exe"));
    }

    #[test]
    fn chave_publica_da_release_esta_pinneada() {
        assert_ne!(CHAVE_PUBLICA_RELEASE, [0; 32]);
        assert!(VerifyingKey::from_bytes(&CHAVE_PUBLICA_RELEASE).is_ok());
    }
}
