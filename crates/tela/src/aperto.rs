//! Aperto de mão da sessão (depois que o caminho UDP abriu):
//!
//!   PC acessado → DESAFIO: chave temporária X25519 (32) · nonce (16) · assinatura Ed25519 (64)
//!                 A assinatura é da IDENTIDADE do PC (a mesma chave pública que o ponto de encontro
//!                 entregou pra quem vê). Quem vê confere: se não bate, tem alguém no meio — aborta.
//!   quem vê     → PEDIDO: chave temporária X25519 (32) · modo · prova (32) · nome de quem pede
//!                 modo SENHA: prova = HMAC-SHA256(senha, transcrito ‖ código)
//!                 modo ACEITE: sem prova; o PC acessado pergunta pro usuário dele.
//!   PC acessado → RESPOSTA: aceito / senha errada / recusado / bloqueado / sem resposta / aguardando
//!
//! Chaves da sessão = HKDF-SHA256(sal = transcrito, X25519(temp, temp) ‖ senha-se-houver).
//! Com senha, quem estiver no meio sem a senha não chega nas chaves, mesmo tendo o tráfego todo.
//! Uma chave por sentido → `Cifra` do transporte.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use silli_transporte::cifra::Cifra;
use silli_transporte::pacote::{tipo, DESAFIO, MAGIA, PROVA, VERSAO};
use x25519_dalek::{PublicKey, StaticSecret};

/// Resposta do PC acessado (reaproveita o tipo 9 do transporte).
pub const RESPOSTA: u8 = 9;

pub const MODO_SENHA: u8 = 1;
pub const MODO_ACEITE: u8 = 2;

pub const ACEITO: u8 = 0;
pub const SENHA_ERRADA: u8 = 1;
pub const RECUSADO: u8 = 2;
pub const BLOQUEADO: u8 = 3;
pub const SEM_RESPOSTA: u8 = 4;
/// Quem está no PC acessado encerrou o acesso (vai cifrado, no meio da sessão).
pub const ENCERRADO: u8 = 5;
pub const AGUARDANDO: u8 = 10;

pub fn texto_resposta(r: u8) -> &'static str {
    match r {
        ACEITO => "conectado",
        SENHA_ERRADA => "senha incorreta",
        RECUSADO => "o outro PC recusou o acesso",
        BLOQUEADO => "acesso por senha bloqueado por tentativas erradas demais — tente mais tarde",
        SEM_RESPOSTA => "ninguém respondeu no outro PC",
        ENCERRADO => "a pessoa do outro PC encerrou o acesso",
        AGUARDANDO => "esperando a pessoa do outro PC aceitar…",
        _ => "o outro PC encerrou",
    }
}

fn cab(t: u8) -> Vec<u8> {
    vec![MAGIA[0], MAGIA[1], VERSAO, t]
}

fn aleatorio<const N: usize>() -> [u8; N] {
    crate::config::aleatorio()
}

/// Identidade de longo prazo deste PC (Ed25519). A pública vai pro ponto de encontro.
pub struct Identidade(SigningKey);

impl Identidade {
    pub fn de_semente(s: [u8; 32]) -> Self {
        Identidade(SigningKey::from_bytes(&s))
    }
    pub fn publica(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }
}

/// O nome do PC vai DENTRO da assinatura: quem vê pode mostrá-lo (recentes) sem risco de falsificação.
fn msg_assinada(temp: &[u8; 32], nonce: &[u8; 16], codigo: u32, nome: &[u8]) -> Vec<u8> {
    let mut m = b"silli-desafio-v2".to_vec();
    m.extend_from_slice(temp);
    m.extend_from_slice(nonce);
    m.extend_from_slice(&codigo.to_le_bytes());
    m.extend_from_slice(nome);
    m
}

fn nome_curto(nome: &str) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    for ch in nome.chars().filter(|c| !c.is_control()) {
        let mut b = [0u8; 4];
        let s = ch.encode_utf8(&mut b);
        if v.len() + s.len() > 64 {
            break;
        }
        v.extend_from_slice(s.as_bytes());
    }
    v
}

fn transcrito(temp_pc: &[u8; 32], nonce: &[u8; 16], temp_quem_ve: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"silli-v1");
    h.update(temp_pc);
    h.update(nonce);
    h.update(temp_quem_ve);
    h.finalize().into()
}

fn prova(senha: &str, th: &[u8; 32], codigo: u32) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(senha.trim().as_bytes())
        .expect("HMAC aceita qualquer chave");
    m.update(th);
    m.update(&codigo.to_le_bytes());
    m.finalize().into_bytes().into()
}

/// (chave PC→quem vê, chave quem vê→PC)
fn chaves(compartilhado: &[u8; 32], th: &[u8; 32], senha: Option<&str>) -> ([u8; 32], [u8; 32]) {
    let mut ikm = compartilhado.to_vec();
    if let Some(s) = senha {
        ikm.extend_from_slice(s.trim().as_bytes());
    }
    let hk = Hkdf::<Sha256>::new(Some(th), &ikm);
    let mut okm = [0u8; 64];
    hk.expand(b"silli chaves de sessao v1", &mut okm)
        .expect("64 bytes cabem no HKDF");
    (okm[..32].try_into().unwrap(), okm[32..].try_into().unwrap())
}

// ---------------------------------------------------------------- lado do PC acessado

pub struct Desafio {
    temp: StaticSecret,
    temp_pub: [u8; 32],
    nonce: [u8; 16],
    codigo: u32,
    pub pacote: Vec<u8>,
}

/// `nome`: como este PC aparece pra quem vê (vai assinado junto).
pub fn desafio(id: &Identidade, codigo: u32, nome: &str) -> Desafio {
    let temp = StaticSecret::from(aleatorio::<32>());
    let temp_pub = PublicKey::from(&temp).to_bytes();
    let nonce = aleatorio::<16>();
    let nome = nome_curto(nome);
    let assinatura: Signature = id.0.sign(&msg_assinada(&temp_pub, &nonce, codigo, &nome));
    let mut p = cab(DESAFIO);
    p.extend_from_slice(&temp_pub);
    p.extend_from_slice(&nonce);
    p.extend_from_slice(&assinatura.to_bytes());
    p.push(nome.len() as u8);
    p.extend_from_slice(&nome);
    Desafio {
        temp,
        temp_pub,
        nonce,
        codigo,
        pacote: p,
    }
}

#[derive(Clone, Debug)]
pub struct Pedido {
    pub temp: [u8; 32],
    pub modo: u8,
    pub prova: [u8; 32],
    pub nome: String,
}

pub fn le_pedido(b: &[u8]) -> Option<Pedido> {
    if tipo(b)? != PROVA || b.len() < 4 + 32 + 1 + 32 + 1 {
        return None;
    }
    let n = (b[69] as usize).min(b.len() - 70);
    Some(Pedido {
        temp: b[4..36].try_into().ok()?,
        modo: b[36],
        prova: b[37..69].try_into().ok()?,
        nome: String::from_utf8_lossy(&b[70..70 + n])
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect(),
    })
}

impl Desafio {
    fn th_e_segredo(&self, p: &Pedido) -> ([u8; 32], [u8; 32]) {
        let th = transcrito(&self.temp_pub, &self.nonce, &p.temp);
        let comp = self
            .temp
            .diffie_hellman(&PublicKey::from(p.temp))
            .to_bytes();
        (th, comp)
    }

    /// Modo senha: confere a prova (comparação em tempo constante).
    pub fn confere_senha(&self, p: &Pedido, senha: &str) -> bool {
        let (th, _) = self.th_e_segredo(p);
        let mut m =
            <Hmac<Sha256> as KeyInit>::new_from_slice(senha.trim().as_bytes()).expect("HMAC");
        m.update(&th);
        m.update(&self.codigo.to_le_bytes());
        m.verify_slice(&p.prova).is_ok()
    }

    /// Cifra deste lado (PC acessado envia com a chave PC→quem vê).
    pub fn cifra(&self, p: &Pedido, senha: Option<&str>) -> Cifra {
        let (th, comp) = self.th_e_segredo(p);
        let (pc_qv, qv_pc) = chaves(&comp, &th, senha);
        Cifra::nova(pc_qv, qv_pc)
    }
}

pub fn pacote_resposta(r: u8) -> Vec<u8> {
    let mut v = cab(RESPOSTA);
    v.push(r);
    v
}

pub fn le_resposta(b: &[u8]) -> Option<u8> {
    (tipo(b)? == RESPOSTA && b.len() >= 5).then(|| b[4])
}

// ---------------------------------------------------------------- lado de quem vê

pub struct DesafioRecebido {
    pub nonce: [u8; 16],
    temp_pc: [u8; 32],
    assinatura: [u8; 64],
    nome_bytes: Vec<u8>,
}

impl DesafioRecebido {
    /// Nome do PC acessado (só confiável depois que `responde` conferiu a assinatura).
    pub fn nome(&self) -> String {
        String::from_utf8_lossy(&self.nome_bytes).to_string()
    }
}

pub fn le_desafio(b: &[u8]) -> Option<DesafioRecebido> {
    if tipo(b)? != DESAFIO || b.len() < 4 + 32 + 16 + 64 + 1 {
        return None;
    }
    let n = (b[116] as usize).min(b.len() - 117);
    Some(DesafioRecebido {
        temp_pc: b[4..36].try_into().ok()?,
        nonce: b[36..52].try_into().ok()?,
        assinatura: b[52..116].try_into().ok()?,
        nome_bytes: b[117..117 + n].to_vec(),
    })
}

/// Responde ao desafio. A identidade do PC acessado deve ter vindo do ponto de encontro e a
/// assinatura do desafio precisa validá-la. `senha` vazia → pede aceite explícito.
pub fn responde(
    d: &DesafioRecebido,
    chave_pc: Option<[u8; 32]>,
    codigo: u32,
    senha: &str,
    nome: &str,
) -> Result<(Vec<u8>, Cifra), &'static str> {
    let k =
        chave_pc.ok_or("o ponto de encontro não confirmou a identidade do PC; conexão abortada")?;
    let vk = VerifyingKey::from_bytes(&k)
        .map_err(|_| "a identidade do PC veio inválida do ponto de encontro")?;
    vk.verify_strict(
        &msg_assinada(&d.temp_pc, &d.nonce, codigo, &d.nome_bytes),
        &Signature::from_bytes(&d.assinatura),
    )
    .map_err(|_| {
        "a identidade do outro PC NÃO confere — conexão abortada (possível interceptação)"
    })?;
    let temp = StaticSecret::from(aleatorio::<32>());
    let temp_pub = PublicKey::from(&temp).to_bytes();
    let th = transcrito(&d.temp_pc, &d.nonce, &temp_pub);
    let comp = temp.diffie_hellman(&PublicKey::from(d.temp_pc)).to_bytes();
    let senha = senha.trim();
    let (modo, pv, s) = if senha.is_empty() {
        (MODO_ACEITE, [0u8; 32], None)
    } else {
        (MODO_SENHA, prova(senha, &th, codigo), Some(senha))
    };
    let (pc_qv, qv_pc) = chaves(&comp, &th, s);
    let mut p = cab(PROVA);
    p.extend_from_slice(&temp_pub);
    p.push(modo);
    p.extend_from_slice(&pv);
    let nome: Vec<u8> = nome.as_bytes().iter().copied().take(64).collect();
    p.push(nome.len() as u8);
    p.extend_from_slice(&nome);
    Ok((p, Cifra::nova(qv_pc, pc_qv)))
}

/// "usuário @ PC" pra mostrar no pedido de aceite.
pub fn meu_nome() -> String {
    format!(
        "{} @ {}",
        std::env::var("USERNAME").unwrap_or_default(),
        std::env::var("COMPUTERNAME").unwrap_or_default()
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    fn conversa(
        senha_qv: &str,
        senha_pc: &str,
        chave_certa: bool,
    ) -> Result<(bool, bool), &'static str> {
        let id = Identidade::de_semente([7; 32]);
        let outro = Identidade::de_semente([8; 32]);
        let d = desafio(&id, 123_456_789, "alcir @ PC-CASA");
        let rec = le_desafio(&d.pacote).unwrap();
        assert_eq!(rec.nome(), "alcir @ PC-CASA");
        let chave = if chave_certa {
            id.publica()
        } else {
            outro.publica()
        };
        let (pedido_b, mut cifra_qv) =
            responde(&rec, Some(chave), 123_456_789, senha_qv, "fulano @ PC")?;
        let pedido = le_pedido(&pedido_b).unwrap();
        assert_eq!(pedido.nome, "fulano @ PC");
        let senha_ok = pedido.modo == MODO_SENHA && d.confere_senha(&pedido, senha_pc);
        let s = if pedido.modo == MODO_SENHA {
            Some(senha_pc)
        } else {
            None
        };
        let mut cifra_pc = d.cifra(&pedido, s);
        // as cifras dos dois lados conversam?
        let ida = cifra_pc.sela(b"imagem");
        let volta = cifra_qv.sela(b"clique");
        let conversa = cifra_qv.abre(&ida).is_some() && cifra_pc.abre(&volta).is_some();
        Ok((senha_ok, conversa))
    }

    #[test]
    fn senha_certa_conversa() {
        assert_eq!(conversa("abcd-efgh", "abcd-efgh", true), Ok((true, true)));
    }

    #[test]
    fn senha_errada_nem_conversa() {
        // mesmo que o PC aceitasse, as chaves não batem: a senha entra na derivação
        assert_eq!(conversa("abcd-efgh", "zzzz-zzzz", true), Ok((false, false)));
    }

    #[test]
    fn aceite_sem_senha_conversa() {
        let (_, conv) = conversa("", "", true).unwrap();
        assert!(conv);
    }

    #[test]
    fn identidade_falsa_aborta() {
        assert!(conversa("abcd-efgh", "abcd-efgh", false).is_err());
    }

    #[test]
    fn identidade_ausente_aborta() {
        let id = Identidade::de_semente([7; 32]);
        let d = desafio(&id, 123_456_789, "pc remoto");
        let recebido = le_desafio(&d.pacote).unwrap();
        assert!(responde(&recebido, None, 123_456_789, "", "local").is_err());
    }
}
