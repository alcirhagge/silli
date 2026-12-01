//! Identidade deste PC: código de 9 dígitos, senha de acesso e "dono" (prova pro ponto de encontro
//! de que o código é nosso). Fica em %APPDATA%\Silli\config.txt, criado na primeira vez.

use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const PONTO_PADRAO: &str = "187.77.224.189:47900";
static PERFIL_PORTATIL: OnceLock<()> = OnceLock::new();

pub fn ativa_portatil() {
    let _ = PERFIL_PORTATIL.set(());
}

pub fn portatil() -> bool {
    PERFIL_PORTATIL.get().is_some()
}

pub fn video_compativel() -> bool {
    static COMPATIVEL: OnceLock<bool> = OnceLock::new();
    *COMPATIVEL.get_or_init(|| std::env::var_os("SILLI_VIDEO_COMPATIVEL").is_some_and(|v| v == "1"))
}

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
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join(if portatil() { "Silli LAN" } else { "Silli" })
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

impl Config {
    pub fn carrega_ou_cria() -> io::Result<Self> {
        let p = caminho();
        if let Ok(txt) = std::fs::read_to_string(&p) {
            let mut c = Config { codigo: 0, dono: [0; 16], senha: String::new(), identidade: [0; 32], pontos: vec![] };
            for l in txt.lines() {
                let Some((k, v)) = l.split_once('=') else { continue };
                match k.trim() {
                    "codigo" => c.codigo = v.trim().parse().unwrap_or(0),
                    "dono" => c.dono = de_hex(v).unwrap_or([0; 16]),
                    "senha" => c.senha = v.trim().to_string(),
                    "identidade" => c.identidade = de_hex(v).unwrap_or([0; 32]),
                    "ponto" => c.pontos.push(v.trim().to_string()),
                    _ => {}
                }
            }
            if c.codigo >= 100_000_000 && c.dono != [0; 16] && !c.senha.is_empty() {
                if c.pontos.is_empty() {
                    c.pontos.push(PONTO_PADRAO.into());
                }
                if c.identidade == [0; 32] {
                    // config de versão antiga: ganha identidade agora
                    c.identidade = aleatorio();
                    c.salva()?;
                }
                return Ok(c);
            }
        }
        let c = Config { codigo: gera_codigo(), dono: aleatorio(), senha: gera_senha(), identidade: aleatorio(), pontos: vec![PONTO_PADRAO.into()] };
        c.salva()?;
        Ok(c)
    }

    pub fn salva(&self) -> io::Result<()> {
        let p = caminho();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut s = format!("codigo={}\ndono={}\nsenha={}\nidentidade={}\n", self.codigo, hex(&self.dono), self.senha, hex(&self.identidade));
        for pt in &self.pontos {
            s.push_str(&format!("ponto={pt}\n"));
        }
        std::fs::write(p, s)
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
}
