//! Conexões recentes (até 10), em %APPDATA%\Silli\recentes.txt:
//!   código <TAB> nome do PC <TAB> último uso (unix) <TAB> senha protegida (hex) ou "-"
//!   <TAB> apelido <TAB> pasta <TAB> qualidade da imagem
//! As pastas (inclusive as vazias) ficam em pastas.txt, uma por linha.
//! A senha só é guardada se a pessoa marcar "lembrar a senha", e vai protegida pelo DPAPI do
//! Windows: só o MESMO usuário, no MESMO PC, consegue abrir. O arquivo copiado pra outro lugar não
//! revela nada.

use std::path::{Path, PathBuf};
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
    /// Última qualidade escolhida para este PC (posição em `qualidade::NIVEIS`).
    pub qualidade: u8,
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
                qualidade: p
                    .get(6)
                    .and_then(|q| q.parse().ok())
                    .filter(|&q: &u8| crate::qualidade::nivel(q.into()).is_some())
                    .unwrap_or(0),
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

fn codifica(lista: &[Recente]) -> String {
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
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.codigo,
            nome,
            r.quando,
            senha,
            limpa_nome(&r.apelido),
            limpa_nome(&r.pasta),
            r.qualidade
        ));
    }
    s
}

/// Troca o arquivo inteiro de uma vez: se algo falhar, o anterior continua lá.
pub fn grava(destino: &Path, dados: &[u8]) -> std::io::Result<()> {
    if let Some(pasta) = destino.parent() {
        std::fs::create_dir_all(pasta)?;
    }
    let mut temporario = destino.as_os_str().to_owned();
    temporario.push(".tmp");
    let temporario = PathBuf::from(temporario);
    std::fs::write(&temporario, dados)?;
    if let Err(e) = std::fs::rename(&temporario, destino) {
        let _ = std::fs::remove_file(temporario);
        return Err(e);
    }
    Ok(())
}

pub fn salva(lista: &[Recente]) -> std::io::Result<()> {
    grava(&caminho(), codifica(lista).as_bytes())
}

// ---------------------------------------------------------------- nomes e pastas

/// Nome escrito pela pessoa: sem quebra de linha nem tabulação, sem espaço sobrando, até 80 letras.
pub fn limpa_nome(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let s: String = s.trim().chars().take(80).collect();
    s.trim_end().to_string()
}

pub fn mesma_pasta(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Junta às pastas salvas as que só aparecem nas conexões (versões antigas), em ordem e sem repetir.
pub fn completa_pastas(pastas: &mut Vec<String>, lista: &[Recente]) {
    let nas_conexoes = lista.iter().map(|r| r.pasta.clone());
    let mut todas: Vec<String> = Vec::new();
    for nome in std::mem::take(pastas).into_iter().chain(nas_conexoes) {
        let nome = limpa_nome(&nome);
        if !nome.is_empty() && !todas.iter().any(|p| mesma_pasta(p, &nome)) {
            todas.push(nome);
        }
    }
    todas.sort_by_key(|p| p.to_lowercase());
    *pastas = todas;
}

/// Cria a pasta ou acha a que já existe com esse nome ("casa" e "Casa" são a mesma).
pub fn cria_pasta(pastas: &mut Vec<String>, nome: &str) -> Option<String> {
    let nome = limpa_nome(nome);
    if nome.is_empty() {
        return None;
    }
    if let Some(p) = pastas.iter().find(|p| mesma_pasta(p, &nome)) {
        return Some(p.clone());
    }
    pastas.push(nome.clone());
    pastas.sort_by_key(|p| p.to_lowercase());
    Some(nome)
}

/// Com o nome de outra pasta que já existe, as duas viram uma só.
pub fn renomeia_pasta(pastas: &mut Vec<String>, lista: &mut [Recente], de: &str, para: &str) {
    if limpa_nome(para).is_empty() {
        return;
    }
    pastas.retain(|p| !mesma_pasta(p, de));
    if let Some(novo) = cria_pasta(pastas, para) {
        for r in lista.iter_mut().filter(|r| mesma_pasta(&r.pasta, de)) {
            r.pasta = novo.clone();
        }
    }
}

/// As conexões não são apagadas: vão para "Sem pasta".
pub fn apaga_pasta(pastas: &mut Vec<String>, lista: &mut [Recente], nome: &str) {
    pastas.retain(|p| !mesma_pasta(p, nome));
    for r in lista.iter_mut().filter(|r| mesma_pasta(&r.pasta, nome)) {
        r.pasta.clear();
    }
}

pub fn carrega_pastas(lista: &[Recente]) -> Vec<String> {
    let txt = std::fs::read_to_string(caminho().with_file_name("pastas.txt")).unwrap_or_default();
    let mut pastas: Vec<String> = txt.lines().map(str::to_string).collect();
    completa_pastas(&mut pastas, lista);
    pastas
}

pub fn salva_pastas(pastas: &[String]) -> std::io::Result<()> {
    let destino = caminho().with_file_name("pastas.txt");
    grava(&destino, (pastas.join("\n") + "\n").as_bytes())
}

/// Onde fica a prévia (papel de parede) da conexão.
pub fn previa(codigo: u32) -> PathBuf {
    caminho()
        .with_file_name("previas")
        .join(format!("{codigo:09}.jpg"))
}

/// Conexão que deu certo: sobe pro topo. `senha` None = não lembrar (apaga se havia).
pub fn lembra(lista: &mut Vec<Recente>, codigo: u32, nome: &str, senha: Option<&str>) {
    let (apelido, pasta, qualidade) = lista
        .iter()
        .find(|r| r.codigo == codigo)
        .map(|r| (r.apelido.clone(), r.pasta.clone(), r.qualidade))
        .unwrap_or_default();
    lista.retain(|r| r.codigo != codigo);
    lista.insert(
        0,
        Recente {
            codigo,
            nome: nome.to_string(),
            apelido,
            pasta,
            qualidade,
            quando: agora(),
            senha: senha.map(str::to_string),
        },
    );
    lista.truncate(MAX);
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
        assert_eq!(organizado[0].qualidade, 0, "arquivo do Build 18");
    }

    fn conexao(codigo: u32, pasta: &str) -> Recente {
        Recente {
            codigo,
            nome: "PC".into(),
            apelido: String::new(),
            pasta: pasta.into(),
            qualidade: 0,
            quando: 1,
            senha: None,
        }
    }

    #[test]
    fn organizacao_e_qualidade_sobrevivem_ao_arquivo() {
        let mut r = conexao(606_330_449, "  Casa\t\n ");
        r.apelido = "PC\tda sala\n".into();
        r.qualidade = 3;
        let lida = decodifica(&codifica(&[r])).remove(0);
        assert_eq!(
            (lida.apelido.as_str(), lida.pasta.as_str(), lida.qualidade),
            ("PCda sala", "Casa", 3)
        );
        let invalida = decodifica("123456789\tPC\t10\t-\t\t\t9\n");
        assert_eq!(invalida[0].qualidade, 0);
    }

    #[test]
    fn pastas_vazias_ficam_e_nomes_iguais_nao_repetem() {
        let lista = [conexao(1, "trabalho"), conexao(2, ""), conexao(3, "Obra")];
        let mut pastas = vec!["Trabalho".to_string(), "Vazia".into(), " ".into()];
        completa_pastas(&mut pastas, &lista);
        assert_eq!(pastas, ["Obra", "Trabalho", "Vazia"]);
        assert_eq!(cria_pasta(&mut pastas, " vazia ").as_deref(), Some("Vazia"));
        assert_eq!(cria_pasta(&mut pastas, "\n "), None);
        assert_eq!(cria_pasta(&mut pastas, "Casa").as_deref(), Some("Casa"));
        assert_eq!(pastas, ["Casa", "Obra", "Trabalho", "Vazia"]);
    }

    #[test]
    fn renomear_junta_e_apagar_pasta_nao_perde_conexoes() {
        let mut lista = [conexao(1, "casa"), conexao(2, "Trabalho"), conexao(3, "")];
        let mut pastas = vec!["Casa".to_string(), "Trabalho".into()];
        renomeia_pasta(&mut pastas, &mut lista, "Casa", "  ");
        assert_eq!(pastas, ["Casa", "Trabalho"], "nome vazio não muda nada");
        renomeia_pasta(&mut pastas, &mut lista, "Casa", "CASA");
        assert_eq!(
            (pastas[0].as_str(), lista[0].pasta.as_str()),
            ("CASA", "CASA")
        );
        renomeia_pasta(&mut pastas, &mut lista, "CASA", "trabalho");
        assert_eq!(pastas, ["Trabalho"]);
        assert_eq!(lista[0].pasta, "Trabalho");
        assert_eq!(lista[2].pasta, "", "quem estava sem pasta continua");
        apaga_pasta(&mut pastas, &mut lista, "trabalho");
        assert!(pastas.is_empty());
        assert_eq!(lista.len(), 3);
        assert!(lista.iter().all(|r| r.pasta.is_empty()));
    }

    #[test]
    fn gravar_troca_o_arquivo_inteiro() {
        let dir = std::env::temp_dir().join(format!("silli-teste-{}", std::process::id()));
        let arquivo = dir.join("previas").join("000000005.jpg");
        grava(&arquivo, b"conteudo antigo e comprido").unwrap();
        grava(&arquivo, b"novo").unwrap();
        assert_eq!(std::fs::read(&arquivo).unwrap(), b"novo");
        assert_eq!(std::fs::read_dir(dir.join("previas")).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
