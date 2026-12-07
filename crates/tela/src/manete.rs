//! Controle de Xbox 360 virtual do modo gamer, pelo driver ViGEmBus (ver `controle.rs`).

use crate::controle::{self, Situacao};
use std::time::{Duration, Instant};
use vigem_client::{Client, Error, TargetId, XButtons, XGamepad, Xbox360Wired};

pub struct Manete {
    alvo: Xbox360Wired<Client>,
    atual: XGamepad,
    ultima: Instant,
}

impl Manete {
    /// Pluga o controle. Ao sair de cena (`drop`), o driver o desconecta.
    pub fn liga() -> Result<Self, Situacao> {
        let erro = |e: Error| match e {
            Error::BusNotFound => Situacao::SemDriver,
            e => Situacao::Erro(format!("{e:?}")),
        };
        let cliente = Client::connect().map_err(erro)?;
        let mut alvo = Xbox360Wired::new(cliente, TargetId::XBOX360_WIRED);
        alvo.plugin().map_err(erro)?;
        alvo.wait_ready().map_err(erro)?;
        Ok(Self {
            alvo,
            atual: XGamepad::default(),
            ultima: Instant::now(),
        })
    }

    pub fn atualiza(&mut self, botoes: u16, gatilhos: u8, eixos: [i8; 4]) {
        self.ultima = Instant::now();
        let (b, lt, rt, e) = controle::xinput(botoes, gatilhos, eixos);
        self.envia(XGamepad {
            buttons: XButtons(b),
            left_trigger: lt,
            right_trigger: rt,
            thumb_lx: e[0],
            thumb_ly: e[1],
            thumb_rx: e[2],
            thumb_ry: e[3],
        });
    }

    /// Conexão engasgou: nada fica apertado no jogo.
    pub fn confere(&mut self, agora: Instant) {
        if agora.saturating_duration_since(self.ultima) > Duration::from_millis(controle::SILENCIO_MS)
        {
            self.envia(XGamepad::default());
        }
    }

    fn envia(&mut self, g: XGamepad) {
        if g != self.atual && self.alvo.update(&g).is_ok() {
            self.atual = g;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::controle::botao;

    /// XINPUT_STATE: pacote (u32) + XINPUT_GAMEPAD (12 bytes).
    #[repr(C)]
    #[derive(Default)]
    struct Leitura {
        pacote: u32,
        botoes: u16,
        lt: u8,
        rt: u8,
        eixos: [i16; 4],
    }

    /// Lê os 4 controles como um jogo leria (XInput).
    fn le_xinput() -> Vec<(u16, u8, u8, [i16; 4])> {
        unsafe {
            let dll = libloading::Library::new("xinput1_4.dll").unwrap();
            let get: libloading::Symbol<unsafe extern "system" fn(u32, *mut Leitura) -> u32> =
                dll.get(b"XInputGetState").unwrap();
            (0..4)
                .filter_map(|i| {
                    let mut l = Leitura::default();
                    (get(i, &mut l) == 0).then_some((l.botoes, l.lt, l.rt, l.eixos))
                })
                .collect()
        }
    }

    fn espera(alvo: (u16, u8, u8, [i16; 4])) {
        let t = Instant::now();
        while !le_xinput().contains(&alvo) {
            assert!(t.elapsed() < Duration::from_secs(3), "{:?}", le_xinput());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "precisa do driver ViGEmBus instalado"]
    fn jogo_enxerga_o_controle_e_ele_some_no_fim() {
        let antes = le_xinput().len();
        let mut m = Manete::liga().expect("ViGEmBus");
        let t = Instant::now();
        while le_xinput().len() != antes + 1 {
            assert!(t.elapsed() < Duration::from_secs(5), "o Windows não viu o controle");
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!("controle visto pelo XInput em {:?}", t.elapsed());
        m.atualiza(botao::A | botao::LB | botao::CIMA, 0xF0, [127, -127, 0, 64]);
        espera((botao::A | botao::LB | botao::CIMA, 0, 255, [32766, -32766, 0, 16512]));
        // Sem notícia do celular por mais de 1 s: tudo solto.
        m.confere(Instant::now() + Duration::from_millis(1100));
        espera((0, 0, 0, [0; 4]));
        drop(m);
        let t = Instant::now();
        while le_xinput().len() != antes {
            assert!(t.elapsed() < Duration::from_secs(3), "o controle não saiu");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
