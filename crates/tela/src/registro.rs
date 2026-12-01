//! Registro de acessos: cada tentativa de entrar neste PC vira uma linha em
//! %APPDATA%\Silli\acessos.log — quando (UTC), de onde, quem, como e o resultado.

use std::io::Write;
use std::net::SocketAddr;

/// Diagnóstico da negociação de rede; nunca recebe senha, chave ou conteúdo da sessão.
pub fn conexao(evento: &str) {
    let linha = format!("{} | {evento}\n", agora_texto());
    let pasta = crate::config::pasta();
    let _ = std::fs::create_dir_all(&pasta);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(pasta.join("conexao.log"))
    {
        let _ = f.write_all(linha.as_bytes());
    }
}

/// "2026-11-05 18:15:14Z" sem depender de biblioteca de datas (algoritmo civil de Howard Hinnant).
pub fn agora_texto() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (dias, seg) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z",
        seg / 3600,
        (seg / 60) % 60,
        seg % 60
    )
}

pub fn anota(de: SocketAddr, nome: &str, modo: &str, resultado: &str) {
    let linha = format!("{} | {de} | {nome} | {modo} | {resultado}\n", agora_texto());
    print!("acesso: {linha}");
    let p = crate::config::pasta().join("acessos.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
    {
        let _ = f.write_all(linha.as_bytes());
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn data_no_formato() {
        let t = super::agora_texto();
        assert_eq!(t.len(), 20);
        assert!(t.starts_with("20"));
        assert!(t.ends_with('Z'));
    }
}
