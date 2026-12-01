//! Conexões recentes (até 10), em %APPDATA%\Silli\recentes.txt:
//!   código <TAB> nome do PC <TAB> último uso (unix) <TAB> senha protegida (hex) ou "-"
//! A senha só é guardada se a pessoa marcar "lembrar a senha", e vai protegida pelo DPAPI do
//! Windows: só o MESMO usuário, no MESMO PC, consegue abrir. O arquivo copiado pra outro lugar não
//! revela nada.

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

#[derive(Clone, Debug)]
pub struct Recente {
    pub codigo: u32,
    /// Nome real, assinado no desafio do anfitrião.
    pub nome: String,
    /// Apelido local escolhido por quem conecta.
    pub apelido: String,
    /// Nome de pasta local para agrupar a conexão; vazio significa sem pasta.
    pub pasta: String,
    pub quando: u64,
    pub senha: Option<String>,
}

const MAX: usize = 100;
/// "Sal" fixo do DPAPI: amarra a proteção a este uso (outro programa do mesmo usuário não abre por engano).
const ENTROPIA: &[u8] = b"silli-recentes-v1";

fn caminho() -> std::path::PathBuf {
    match std::env::var_os("APPDATA") {
        Some(base) => std::path::PathBuf::from(base)
            .join("Silli")
            .join("recentes.txt"),
        None => crate::config::pasta().join("recentes.txt"),
    }
}

fn decodifica(txt: &str) -> Vec<Recente> {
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
                senha: (p[3] != "-")
                    .then(|| de_hex(p[3]).and_then(|b| desprotege(&b)))
                    .flatten(),
                apelido: p.get(4).copied().unwrap_or_default().to_string(),
                pasta: p.get(5).copied().unwrap_or_default().to_string(),
            })
        })
        .take(MAX)
        .collect()
}

fn agora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr() as *mut u8,
    }
}

pub fn protege(segredo: &str) -> Option<Vec<u8>> {
    unsafe {
        let (entrada, entropia) = (blob(segredo.as_bytes()), blob(ENTROPIA));
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &entrada,
            windows::core::w!("Silli"),
            Some(&entropia),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut saida,
        )
        .ok()?;
        let v = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        Some(v)
    }
}

pub fn desprotege(b: &[u8]) -> Option<String> {
    unsafe {
        let (entrada, entropia) = (blob(b), blob(ENTROPIA));
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &entrada,
            None,
            Some(&entropia),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut saida,
        )
        .ok()?;
        let s = String::from_utf8(
            std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec(),
        )
        .ok();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        s
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn de_hex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0)
        .then(|| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()
        })
        .flatten()
}

pub fn carrega() -> Vec<Recente> {
    let destino = caminho();
    // Antes, os recentes seguiam config::pasta(): isso mudava de %APPDATA% para
    // %ProgramData% quando o serviço era instalado. Traz o arquivo antigo de volta
    // ao perfil do usuário uma vez, sem perder conexões de nenhum dos dois arquivos.
    let legado = crate::config::pasta().join("recentes.txt");
    let marcador = destino.with_file_name("recentes-v2-migrado");
    let mut lista = std::fs::read_to_string(&destino)
        .map(|txt| decodifica(&txt))
        .unwrap_or_default();
    if legado != destino && !marcador.exists() {
        if let Ok(txt) = std::fs::read_to_string(&legado) {
            for recente in decodifica(&txt) {
                if let Some(atual) = lista
                    .iter_mut()
                    .find(|atual| atual.codigo == recente.codigo)
                {
                    if recente.quando > atual.quando {
                        *atual = recente;
                    }
                } else {
                    lista.push(recente);
                }
            }
            lista.sort_by(|a, b| b.quando.cmp(&a.quando));
            lista.truncate(MAX);
            if salva(&lista).is_ok() {
                if let Some(pasta) = destino.parent() {
                    if std::fs::create_dir_all(pasta).is_ok() {
                        let _ = std::fs::write(marcador, b"2\n");
                    }
                }
            }
        }
    }
    lista
}

pub fn salva(lista: &[Recente]) -> std::io::Result<()> {
    let mut s = String::new();
    for r in lista.iter().take(MAX) {
        let senha = r
            .senha
            .as_deref()
            .and_then(protege)
            .map(|b| hex(&b))
            .unwrap_or_else(|| "-".into());
        let nome: String = r
            .nome
            .chars()
            .filter(|c| *c != '\t' && !c.is_control())
            .collect();
        let apelido: String = r
            .apelido
            .chars()
            .filter(|c| *c != '\t' && !c.is_control())
            .take(80)
            .collect();
        let pasta: String = r
            .pasta
            .chars()
            .filter(|c| *c != '\t' && !c.is_control())
            .take(80)
            .collect();
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            r.codigo, nome, r.quando, senha, apelido, pasta
        ));
    }
    let destino = caminho();
    if let Some(pasta) = destino.parent() {
        std::fs::create_dir_all(pasta)?;
    }
    let temporario = destino.with_extension("txt.tmp");
    std::fs::write(&temporario, s)?;
    if let Err(e) = std::fs::rename(&temporario, &destino) {
        let _ = std::fs::remove_file(temporario);
        return Err(e);
    }
    Ok(())
}

/// Conexão que deu certo: sobe pro topo. `senha` None = não lembrar (apaga se havia).
pub fn lembra(lista: &mut Vec<Recente>, codigo: u32, nome: &str, senha: Option<&str>) {
    let (apelido, pasta) = lista
        .iter()
        .find(|r| r.codigo == codigo)
        .map(|r| (r.apelido.clone(), r.pasta.clone()))
        .unwrap_or_default();
    lista.retain(|r| r.codigo != codigo);
    lista.insert(
        0,
        Recente {
            codigo,
            nome: nome.to_string(),
            apelido,
            pasta,
            quando: agora(),
            senha: senha.map(str::to_string),
        },
    );
    lista.truncate(MAX);
    let _ = salva(lista);
}

pub fn esquece(lista: &mut Vec<Recente>, codigo: u32) {
    lista.retain(|r| r.codigo != codigo);
    let _ = salva(lista);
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
        assert!(
            !b.windows(9).any(|w| w == b"k7mq-2xpt"),
            "não pode ficar em claro"
        );
        assert_eq!(desprotege(&b).as_deref(), Some("k7mq-2xpt"));
        assert!(desprotege(&b[..b.len() - 1]).is_none());
    }

    #[test]
    fn recentes_legados_e_organizados_sao_lidos() {
        let legado = decodifica("123456789\tPC do escritório\t10\t-\n");
        assert_eq!(legado.len(), 1);
        assert_eq!(legado[0].apelido, "");
        assert_eq!(legado[0].pasta, "");

        let organizado = decodifica("123456789\tPC do escritório\t10\t-\tEscritório\tTrabalho\n");
        assert_eq!(organizado[0].apelido, "Escritório");
        assert_eq!(organizado[0].pasta, "Trabalho");
    }
}
