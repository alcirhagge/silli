//! Ferramenta local para provisionar a chave de release e assinar manifestos.
//! A semente privada fica protegida pelo DPAPI do usuário atual.
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{io, path::PathBuf};
use windows::Win32::{
    Foundation::{LocalFree, HLOCAL},
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    }
}

fn protege(seed: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let input = blob(seed);
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &input,
            windows::core::w!("Silli release signer"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| io::Error::other(e.to_string()))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(bytes)
    }
}

fn desprotege(dados: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let input = blob(dados);
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| io::Error::other(e.to_string()))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(bytes)
    }
}

fn caminho_chave() -> io::Result<PathBuf> {
    let appdata =
        std::env::var_os("APPDATA").ok_or_else(|| io::Error::other("APPDATA não está definido"))?;
    Ok(PathBuf::from(appdata)
        .join("Silli")
        .join("update-signing-key-v2.dpapi"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn valida_nome(nome: &str) -> bool {
    nome.len() <= 120
        && nome.ends_with(".exe")
        && !nome.contains("..")
        && nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn init() -> io::Result<()> {
    let path = caminho_chave()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| io::Error::other(e.to_string()))?;
    let signing = SigningKey::from_bytes(&seed);
    let encrypted = protege(&seed)?;
    seed.fill(0);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                io::Error::other("a chave de assinatura já existe; não será substituída")
            } else {
                e
            }
        })?;
    use std::io::Write;
    file.write_all(&encrypted)?;
    file.sync_all()?;
    println!("public_key={}", hex(&signing.verifying_key().to_bytes()));
    println!("private_key=protegida pelo DPAPI do Windows em APPDATA\\Silli");
    Ok(())
}

fn assina(instalador: &str, build: u32) -> io::Result<()> {
    let path = PathBuf::from(instalador);
    let nome = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("nome de instalador inválido"))?;
    if !valida_nome(nome) {
        return Err(io::Error::other(
            "nome deve conter somente letras, números, ponto, hífen ou sublinhado",
        ));
    }
    let bytes = std::fs::read(&path)?;
    if bytes.is_empty() || bytes.len() as u64 > 250 * 1024 * 1024 {
        return Err(io::Error::other("tamanho do instalador fora do limite"));
    }
    let signing = carrega_chave()?;
    let hash = hex(&Sha256::digest(&bytes));
    let corpo = format!(
        "SILLI-UPDATE-1\nversion=0.1.0\nbuild={build}\nsize={}\nsha256={hash}\ninstaller={nome}\n",
        bytes.len()
    );
    let assinatura_bytes = signing.sign(corpo.as_bytes());
    signing
        .verifying_key()
        .verify_strict(corpo.as_bytes(), &assinatura_bytes)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let assinatura = hex(&assinatura_bytes.to_bytes());
    print!("{corpo}signature={assinatura}\n");
    Ok(())
}

fn carrega_chave() -> io::Result<SigningKey> {
    let chave_cifrada = std::fs::read(caminho_chave()?)?;
    let mut seed: [u8; 32] = desprotege(&chave_cifrada)?
        .try_into()
        .map_err(|_| io::Error::other("chave privada protegida inválida"))?;
    let chave = SigningKey::from_bytes(&seed);
    seed.fill(0);
    Ok(chave)
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "init" => init(),
        [cmd] if cmd == "public-key" => {
            println!(
                "public_key={}",
                hex(&carrega_chave()?.verifying_key().to_bytes())
            );
            Ok(())
        }
        [cmd, arquivo, build] if cmd == "sign" => assina(
            arquivo,
            build
                .parse()
                .map_err(|_| io::Error::other("build inválida"))?,
        ),
        _ => Err(io::Error::other(
            "uso: silli-release-signer init | public-key | sign <instalador.exe> <build>",
        )),
    }
}
