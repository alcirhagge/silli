//! Conexões recentes (até 10), em %APPDATA%\Silli\recentes.txt:
//!   código <TAB> nome do PC <TAB> último uso (unix) <TAB> senha protegida (hex) ou "-"
//! A senha só é guardada se a pessoa marcar "lembrar a senha", e vai protegida pelo DPAPI do
//! Windows: só o MESMO usuário, no MESMO PC, consegue abrir. O arquivo copiado pra outro lugar não
//! revela nada.

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

#[derive(Clone, Debug)]
pub struct Recente {
    pub codigo: u32,
    pub nome: String,
    pub quando: u64,
    pub senha: Option<String>,
}

const MAX: usize = 10;
/// "Sal" fixo do DPAPI: amarra a proteção a este uso (outro programa do mesmo usuário não abre por engano).
const ENTROPIA: &[u8] = b"silli-recentes-v1";

fn caminho() -> std::path::PathBuf {
    crate::config::pasta().join("recentes.txt")
}

fn agora() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}

pub fn protege(segredo: &str) -> Option<Vec<u8>> {
    unsafe {
        let (entrada, entropia) = (blob(segredo.as_bytes()), blob(ENTROPIA));
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&entrada, windows::core::w!("Silli"), Some(&entropia), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida).ok()?;
        let v = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        Some(v)
    }
}

pub fn desprotege(b: &[u8]) -> Option<String> {
    unsafe {
        let (entrada, entropia) = (blob(b), blob(ENTROPIA));
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&entrada, None, Some(&entropia), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida).ok()?;
        let s = String::from_utf8(std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec()).ok();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        s
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn de_hex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect::<Option<Vec<u8>>>()).flatten()
}

pub fn carrega() -> Vec<Recente> {
    let Ok(txt) = std::fs::read_to_string(caminho()) else { return vec![] };
    txt.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split('\t').collect();
            if p.len() < 4 {
                return None;
            }
            Some(Recente {
                codigo: p[0].parse().ok()?,
                nome: p[1].to_string(),
                quando: p[2].parse().unwrap_or(0),
                senha: (p[3] != "-").then(|| de_hex(p[3]).and_then(|b| desprotege(&b))).flatten(),
            })
        })
        .take(MAX)
        .collect()
}

pub fn salva(lista: &[Recente]) {
    let mut s = String::new();
    for r in lista.iter().take(MAX) {
        let senha = r.senha.as_deref().and_then(protege).map(|b| hex(&b)).unwrap_or_else(|| "-".into());
        let nome: String = r.nome.chars().filter(|c| *c != '\t' && !c.is_control()).collect();
        s.push_str(&format!("{}\t{}\t{}\t{}\n", r.codigo, nome, r.quando, senha));
    }
    let _ = std::fs::create_dir_all(crate::config::pasta());
    let _ = std::fs::write(caminho(), s);
}

/// Conexão que deu certo: sobe pro topo. `senha` None = não lembrar (apaga se havia).
pub fn lembra(lista: &mut Vec<Recente>, codigo: u32, nome: &str, senha: Option<&str>) {
    lista.retain(|r| r.codigo != codigo);
    lista.insert(0, Recente { codigo, nome: nome.to_string(), quando: agora(), senha: senha.map(str::to_string) });
    lista.truncate(MAX);
    salva(lista);
}

pub fn esquece(lista: &mut Vec<Recente>, codigo: u32) {
    lista.retain(|r| r.codigo != codigo);
    salva(lista);
}

pub fn ha_quanto(quando: u64) -> String {
    let s = agora().saturating_sub(quando);
    match s {
        0..=59 => "agora há pouco".into(),
        60..=3599 => format!("há {} min", s / 60),
        3600..=86_399 => format!("há {} h", s / 3600),
        _ => format!("há {} dia(s)", s / 86_400),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dpapi_ida_e_volta() {
        let b = protege("k7mq-2xpt").expect("DPAPI disponível");
        assert!(!b.windows(9).any(|w| w == b"k7mq-2xpt"), "não pode ficar em claro");
        assert_eq!(desprotege(&b).as_deref(), Some("k7mq-2xpt"));
        assert!(desprotege(&b[..b.len() - 1]).is_none());
    }
}
