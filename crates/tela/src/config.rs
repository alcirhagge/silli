//! Identidade deste PC: código de 9 dígitos, senha de acesso e "dono" (prova pro ponto de encontro
//! de que o código é nosso). Fica em %APPDATA%\Silli\config.txt, criado na primeira vez.

use std::io;
use std::path::PathBuf;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN,
    CRYPT_INTEGER_BLOB,
};

pub const PONTO_PADRAO: &str = "187.77.224.189:47900";

#[derive(Clone, Debug)]
pub struct Config {
    pub codigo: u32,
    pub dono: [u8; 16],
    pub senha: String,
    /// Semente da identidade Ed25519 deste PC (a pública vai pro ponto de encontro).
    pub identidade: [u8; 32],
    /// Pontos de encontro (host:porta), em ordem. A VPS fica fora da rede do ISP; uma VM interna entra depois.
    pub pontos: Vec<String>,
}

pub fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("gerador aleatório do sistema");
    b
}

pub fn gera_codigo() -> u32 {
    100_000_000 + u32::from_le_bytes(aleatorio::<4>()) % 900_000_000
}

/// 8 letras/dígitos sem os que confundem (0/o, 1/l/i), em dois grupos: "k7mq-2xpt".
pub fn gera_senha() -> String {
    const A: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let b = aleatorio::<8>();
    let s: String = b.iter().map(|x| A[*x as usize % A.len()] as char).collect();
    format!("{}-{}", &s[..4], &s[4..])
}

pub fn pasta() -> PathBuf {
    if crate::servico::usa_config_sistema() {
        return crate::servico::pasta();
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Silli")
}

fn caminho() -> PathBuf {
    pasta().join("config.txt")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn de_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn de_hex_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

const SENHA_ENTROPIA: &[u8] = b"silli-config-password-v1";

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    }
}

fn protege_segredo(segredo: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let entrada = blob(segredo);
        let entropia = blob(SENHA_ENTROPIA);
        let mut saida = CRYPT_INTEGER_BLOB::default();
        let flags = if crate::servico::usa_config_sistema() {
            CRYPTPROTECT_UI_FORBIDDEN | CRYPTPROTECT_LOCAL_MACHINE
        } else {
            CRYPTPROTECT_UI_FORBIDDEN
        };
        CryptProtectData(
            &entrada,
            windows::core::w!("Silli"),
            Some(&entropia),
            None,
            None,
            flags,
            &mut saida,
        )
        .map_err(|e| {
            io::Error::other(format!(
                "não protegeu a configuração do Silli no Windows: {e}"
            ))
        })?;
        let protegida = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        Ok(protegida)
    }
}

fn desprotege_segredo(protegida: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let entrada = blob(protegida);
        let entropia = blob(SENHA_ENTROPIA);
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
        .map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("não abriu a senha protegida do Silli: {e}"),
            )
        })?;
        let bytes = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(saida.pbData as _)));
        Ok(bytes)
    }
}

impl Config {
    pub fn carrega_ou_cria() -> io::Result<Self> {
        let p = caminho();
        if let Ok(txt) = std::fs::read_to_string(&p) {
            let mut c = Config {
                codigo: 0,
                dono: [0; 16],
                senha: String::new(),
                identidade: [0; 32],
                pontos: vec![],
            };
            let mut dados_legados = false;
            for l in txt.lines() {
                let Some((k, v)) = l.split_once('=') else {
                    continue;
                };
                match k.trim() {
                    "codigo" => c.codigo = v.trim().parse().unwrap_or(0),
                    "dono" => {
                        c.dono = de_hex(v).unwrap_or([0; 16]);
                        dados_legados = true;
                    }
                    "dono_protegido" => {
                        let bytes = de_hex_bytes(v).ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "dono protegido do Silli malformado",
                            )
                        })?;
                        c.dono = desprotege_segredo(&bytes)?.try_into().map_err(|_| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "dono protegido do Silli inválido",
                            )
                        })?;
                    }
                    "senha" => {
                        c.senha = v.trim().to_string();
                        dados_legados = true;
                    }
                    "senha_protegida" => {
                        let protegido = de_hex_bytes(v).ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "senha protegida do Silli malformada",
                            )
                        })?;
                        c.senha =
                            String::from_utf8(desprotege_segredo(&protegido)?).map_err(|e| {
                                io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    format!("senha protegida inválida: {e}"),
                                )
                            })?;
                    }
                    "identidade" => {
                        c.identidade = de_hex(v).unwrap_or([0; 32]);
                        dados_legados = true;
                    }
                    "identidade_protegida" => {
                        let bytes = de_hex_bytes(v).ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "identidade protegida do Silli malformada",
                            )
                        })?;
                        c.identidade = desprotege_segredo(&bytes)?.try_into().map_err(|_| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "identidade protegida do Silli inválida",
                            )
                        })?;
                    }
                    "ponto" => c.pontos.push(v.trim().to_string()),
                    _ => {}
                }
            }
            if c.codigo >= 100_000_000 && c.dono != [0; 16] {
                if c.pontos.is_empty() {
                    c.pontos.push(PONTO_PADRAO.into());
                }
                if c.identidade == [0; 32] {
                    // config de versão antiga: ganha identidade agora
                    c.identidade = aleatorio();
                    c.salva()?;
                }
                if dados_legados {
                    c.salva()?;
                }
                return Ok(c);
            }
        }
        let c = Config {
            codigo: gera_codigo(),
            dono: aleatorio(),
            senha: gera_senha(),
            identidade: aleatorio(),
            pontos: vec![PONTO_PADRAO.into()],
        };
        c.salva()?;
        Ok(c)
    }

    pub fn salva(&self) -> io::Result<()> {
        let p = caminho();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let dono = hex(&protege_segredo(&self.dono)?);
        let senha = hex(&protege_segredo(self.senha.as_bytes())?);
        let identidade = hex(&protege_segredo(&self.identidade)?);
        let mut s = format!(
            "codigo={}\ndono_protegido={}\nsenha_protegida={}\nidentidade_protegida={}\n",
            self.codigo, dono, senha, identidade
        );
        for pt in &self.pontos {
            s.push_str(&format!("ponto={pt}\n"));
        }
        let tmp = p.with_file_name("config.txt.tmp");
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp)?;
        use std::io::Write;
        f.write_all(s.as_bytes())?;
        f.sync_all()?;
        drop(f);
        if let Err(e) = std::fs::rename(&tmp, &p) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn senha_e_codigo_no_formato() {
        let s = gera_senha();
        assert_eq!(s.len(), 9);
        assert_eq!(&s[4..5], "-");
        let c = gera_codigo();
        assert!((100_000_000..1_000_000_000).contains(&c));
        assert_eq!(de_hex::<16>(&hex(&[0xAB; 16])), Some([0xAB; 16]));
        assert_eq!(de_hex::<32>(&hex(&[0x0F; 32])), Some([0x0F; 32]));
    }

    #[test]
    fn segredos_da_config_sao_protegidos_pelo_dpapi() {
        let claro = b"identidade e senha do Silli";
        let protegido = protege_segredo(claro).unwrap();
        assert_ne!(protegido, claro);
        assert!(!protegido.windows(claro.len()).any(|janela| janela == claro));
        assert_eq!(desprotege_segredo(&protegido).unwrap(), claro);
    }
}
