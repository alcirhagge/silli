//! Modo gamer: o celular vira um controle de Xbox 360 no PC acessado.
//!
//! 1. O celular pede `CMD_CONTROLE` (arg 1 = liga, 0 = desliga). PC antigo ignora o comando, sem
//!    desalinhar o canal de entrada.
//! 2. O PC responde com uma mensagem `CONTROLE:<situação>` (ver [`Situacao`]).
//! 3. Só depois de `CONTROLE:pronto` o celular manda `Ev::Manete`: o estado inteiro do controle a
//!    cada mudança e, parado, a cada 250 ms. Sem notícia por 1 s, o PC solta tudo (neutro).
//!
//! Este arquivo também entra no núcleo do Android (`crates/movel`), por isso não usa o driver.

/// Prefixo da resposta do PC (mensagem tipo 13, como a confirmação da qualidade).
const PREFIXO: &str = "CONTROLE:";

/// Sem `Ev::Manete` por este tempo, o PC volta o controle ao neutro.
pub const SILENCIO_MS: u64 = 1000;

/// O celular repete o estado parado neste intervalo (bem abaixo do `SILENCIO_MS`).
pub const REPETE_MS: u64 = 250;

/// Bits de `Ev::Manete::botoes`: os mesmos do XInput (`XINPUT_GAMEPAD_*`).
pub mod botao {
    pub const CIMA: u16 = 0x0001;
    pub const BAIXO: u16 = 0x0002;
    pub const ESQUERDA: u16 = 0x0004;
    pub const DIREITA: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const L3: u16 = 0x0040;
    pub const R3: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
    /// O guia (0x0400) fica de fora: o Windows o reserva para a Game Bar.
    pub const VALIDOS: u16 = 0xF3FF;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situacao {
    /// O controle de Xbox está plugado no PC.
    Pronto,
    /// O driver ViGEmBus não está instalado.
    SemDriver,
    /// O driver existe mas recusou (o texto vai para o registro e para a tela do celular).
    Erro(String),
    /// Desplugado a pedido do celular.
    Desligado,
}

pub fn mensagem(s: &Situacao) -> String {
    match s {
        Situacao::Pronto => format!("{PREFIXO}pronto"),
        Situacao::SemDriver => format!("{PREFIXO}sem-driver"),
        Situacao::Erro(e) => format!("{PREFIXO}erro:{e}"),
        Situacao::Desligado => format!("{PREFIXO}desligado"),
    }
}

/// None = outra mensagem. Uma situação desconhecida (PC mais novo) vira erro, com o texto.
pub fn le_mensagem(m: &str) -> Option<Situacao> {
    let s = m.strip_prefix(PREFIXO)?;
    Some(match s {
        "pronto" => Situacao::Pronto,
        "sem-driver" => Situacao::SemDriver,
        "desligado" => Situacao::Desligado,
        _ => Situacao::Erro(s.strip_prefix("erro:").unwrap_or(s).chars().take(120).collect()),
    })
}

/// Estado em XInput: (botões, gatilho esquerdo, gatilho direito, lx, ly, rx, ry).
/// Os gatilhos vêm em 0–15 (um nibble cada) e os eixos em ±127: cabem num evento de 8 bytes.
pub fn xinput(botoes: u16, gatilhos: u8, eixos: [i8; 4]) -> (u16, u8, u8, [i16; 4]) {
    let g = |n: u8| (n & 0x0F) * 17;
    // ±127 vira ±32766; -128 (que o celular não manda) não passa do limite.
    let e = |v: i8| (v.max(-127) as i16) * 258;
    (
        botoes & botao::VALIDOS,
        g(gatilhos),
        g(gatilhos >> 4),
        [e(eixos[0]), e(eixos[1]), e(eixos[2]), e(eixos[3])],
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagens_ida_e_volta() {
        for s in [
            Situacao::Pronto,
            Situacao::SemDriver,
            Situacao::Desligado,
            Situacao::Erro("BusVersionMismatch".into()),
        ] {
            assert_eq!(le_mensagem(&mensagem(&s)), Some(s));
        }
        assert_eq!(le_mensagem("QUALIDADE:2"), None);
        assert_eq!(
            le_mensagem("CONTROLE:novidade"),
            Some(Situacao::Erro("novidade".into()))
        );
    }

    #[test]
    fn xinput_usa_a_faixa_inteira_sem_estourar() {
        let (b, lt, rt, e) = xinput(0xFFFF, 0xF0, [127, -127, -128, 0]);
        assert_eq!(b, 0xF3FF, "o guia nunca passa");
        assert_eq!((lt, rt), (0, 255));
        assert_eq!(e, [32766, -32766, -32766, 0]);
        let (_, lt, rt, _) = xinput(0, 0x0F, [0; 4]);
        assert_eq!((lt, rt), (255, 0));
    }
}
