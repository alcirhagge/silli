//! Texto copiado entre o celular e o PC, com o protocolo do Windows (`social`): cada lado diz a
//! cada 1 s se permite; só passa texto quando os DOIS permitem. O texto vai em pedaços, o outro
//! lado confirma, e sem confirmação repete a cada 500 ms (até 12 vezes).
//!
//! O app manda o que foi copiado no celular (`copiou`) e busca o que chegou do PC (`recebido`).

use crate::social::{self, Pacote, ReceptorClipboard};
use std::time::{Duration, Instant};

const CONFIG_A_CADA: Duration = Duration::from_secs(1);
const REPETE_A_CADA: Duration = Duration::from_millis(500);
const MAX_TENTATIVAS: u8 = 12;

pub struct Texto {
    /// Este celular permite (opção do app).
    pub ligado: bool,
    /// O PC disse que permite.
    pub do_pc: bool,
    /// Último texto enviado ou recebido: o que o app grava não volta como "copiado".
    ultimo: Option<String>,
    a_enviar: Option<String>,
    pendente: Option<(u32, Vec<Vec<u8>>, Instant, u8)>,
    receptor: ReceptorClipboard,
    proximo_id: u32,
    proxima_config: Instant,
    /// Texto do PC esperando o app pôr na área de transferência.
    pub recebido: Option<String>,
    pub situacao: String,
}

impl Texto {
    pub fn novo(ligado: bool, id_inicial: u32) -> Self {
        let mut t = Self {
            ligado,
            do_pc: false,
            ultimo: None,
            a_enviar: None,
            pendente: None,
            receptor: ReceptorClipboard::default(),
            proximo_id: id_inicial,
            proxima_config: Instant::now(),
            recebido: None,
            situacao: String::new(),
        };
        t.atualiza_situacao();
        t
    }

    pub fn liga(&mut self, sim: bool) {
        if self.ligado == sim {
            return;
        }
        self.ligado = sim;
        self.pendente = None;
        self.a_enviar = None;
        self.ultimo = None;
        self.recebido = None;
        self.receptor = ReceptorClipboard::default();
        self.proxima_config = Instant::now();
        self.atualiza_situacao();
    }

    /// O app viu a área de transferência do celular mudar.
    pub fn copiou(&mut self, texto: String) {
        if self.ligado && !texto.is_empty() && self.ultimo.as_deref() != Some(texto.as_str()) {
            self.a_enviar = Some(texto);
        }
    }

    fn atualiza_situacao(&mut self) {
        self.situacao = match (self.ligado, self.do_pc) {
            (false, _) => String::new(),
            (true, true) => "Texto copiado sincronizado com o PC.".into(),
            (true, false) => {
                "Ligue também no PC: Configurações → Texto copiado → Sincronizar durante a sessão."
                    .into()
            }
        };
    }

    /// Pacote cifrado que chegou do PC. Devolve true se era daqui (e as respostas em `saida`).
    pub fn chegou(&mut self, p: &[u8], saida: &mut Vec<Vec<u8>>) -> bool {
        match social::le(p) {
            Some(Pacote::ClipboardConfiguracao { habilitada }) => {
                if self.do_pc != habilitada {
                    self.do_pc = habilitada;
                    if !habilitada {
                        self.pendente = None;
                    }
                    self.atualiza_situacao();
                }
                true
            }
            Some(Pacote::ClipboardParte { .. }) => {
                if self.ligado && self.do_pc {
                    match self.receptor.recebe(p) {
                        Some((id, Some(texto))) => {
                            self.ultimo = Some(texto.clone());
                            self.recebido = Some(texto);
                            saida.extend(self.receptor.confirma(id));
                        }
                        Some((id, None)) => saida.extend(self.receptor.ack_duplicado(id)),
                        None => {}
                    }
                }
                true
            }
            Some(Pacote::ClipboardAck { id }) => {
                if self.pendente.as_ref().is_some_and(|p| p.0 == id) {
                    self.pendente = None;
                    self.situacao = "Texto copiado enviado ao PC.".into();
                }
                true
            }
            _ => false,
        }
    }

    /// Chamado a cada volta da rede com a sessão autenticada: o que mandar agora.
    pub fn tick(&mut self, agora: Instant, saida: &mut Vec<Vec<u8>>) {
        if agora >= self.proxima_config {
            saida.push(social::clipboard_configuracao(self.ligado));
            self.proxima_config = agora + CONFIG_A_CADA;
        }
        if !(self.ligado && self.do_pc) {
            return;
        }
        if self.pendente.is_none() {
            if let Some(texto) = self.a_enviar.take() {
                let id = self.proximo_id;
                self.proximo_id = self.proximo_id.wrapping_add(1);
                match social::clipboard(id, &texto) {
                    Some(pacotes) => {
                        saida.extend(pacotes.iter().cloned());
                        self.ultimo = Some(texto);
                        self.pendente = Some((id, pacotes, agora, 1));
                    }
                    None => self.situacao = "Texto grande demais (até 16 KB).".into(),
                }
            }
        }
        let mut falhou = false;
        if let Some((_, pacotes, enviado, tentativas)) = self.pendente.as_mut() {
            if agora.saturating_duration_since(*enviado) >= REPETE_A_CADA {
                if *tentativas >= MAX_TENTATIVAS {
                    falhou = true;
                } else {
                    saida.extend(pacotes.iter().cloned());
                    *enviado = agora;
                    *tentativas += 1;
                }
            }
        }
        if falhou {
            self.pendente = None;
            self.situacao = "O PC não confirmou o texto copiado.".into();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Algumas voltas da rede: cada lado faz o `tick` e entrega tudo ao outro.
    fn conversa(cel: &mut Texto, pc: &mut Texto, agora: Instant) {
        let mut para_cel: Vec<Vec<u8>> = Vec::new();
        for volta in 0..6u64 {
            let t = agora + Duration::from_millis(10 * volta);
            let mut para_pc: Vec<Vec<u8>> = Vec::new();
            for p in std::mem::take(&mut para_cel) {
                assert!(cel.chegou(&p, &mut para_pc), "o celular reconhece tudo que o PC manda");
            }
            cel.tick(t, &mut para_pc);
            for p in para_pc {
                assert!(pc.chegou(&p, &mut para_cel), "o PC reconhece tudo que o celular manda");
            }
            pc.tick(t, &mut para_cel);
        }
    }

    #[test]
    fn so_passa_quando_os_dois_permitem() {
        let t = Instant::now();
        let mut cel = Texto::novo(true, 1);
        let mut pc = Texto::novo(false, 1000);
        conversa(&mut cel, &mut pc, t);
        assert!(!cel.do_pc);
        assert!(cel.situacao.contains("Ligue também no PC"), "{}", cel.situacao);
        cel.copiou("segredo".into());
        let mut saida = Vec::new();
        cel.tick(t + Duration::from_millis(10), &mut saida);
        assert!(saida.iter().all(|p| social::le(p).is_some() && !matches!(social::le(p), Some(Pacote::ClipboardParte { .. }))));
        pc.liga(true);
        conversa(&mut cel, &mut pc, t + Duration::from_secs(2));
        assert!(cel.do_pc && pc.do_pc);
        assert_eq!(pc.recebido.as_deref(), Some("segredo"), "o que ficou na fila vai quando o PC libera");
        assert!(cel.pendente.is_none(), "o PC confirmou");
    }

    #[test]
    fn texto_do_pc_chega_e_nao_volta_como_eco() {
        let t = Instant::now();
        let mut cel = Texto::novo(true, 1);
        let mut pc = Texto::novo(true, 1000);
        conversa(&mut cel, &mut pc, t);
        let grande = "ação ".repeat(400); // vários pedaços, com acento
        pc.copiou(grande.clone());
        conversa(&mut cel, &mut pc, t + Duration::from_secs(2));
        assert_eq!(cel.recebido.take().as_deref(), Some(grande.as_str()));
        // O app grava na área de transferência e o Android avisa "mudou": não manda de volta.
        cel.copiou(grande);
        let mut saida = Vec::new();
        cel.tick(t + Duration::from_secs(3), &mut saida);
        assert!(saida.iter().all(|p| !matches!(social::le(p), Some(Pacote::ClipboardParte { .. }))));
    }

    #[test]
    fn sem_confirmacao_repete_e_desiste() {
        let t = Instant::now();
        let mut cel = Texto::novo(true, 1);
        let mut s = Vec::new();
        cel.chegou(&social::clipboard_configuracao(true), &mut s);
        cel.copiou("oi".into());
        let mut envios = 0;
        for i in 0..20u64 {
            let mut saida = Vec::new();
            cel.tick(t + Duration::from_millis(500 * i), &mut saida);
            envios += saida
                .iter()
                .filter(|p| matches!(social::le(p), Some(Pacote::ClipboardParte { .. })))
                .count();
        }
        assert_eq!(envios, MAX_TENTATIVAS as usize);
        assert!(cel.situacao.contains("não confirmou"));
    }

    #[test]
    fn desligado_nao_recebe_nem_manda() {
        let t = Instant::now();
        let mut cel = Texto::novo(false, 1);
        let mut pc = Texto::novo(true, 1000);
        conversa(&mut cel, &mut pc, t);
        pc.copiou("do pc".into());
        conversa(&mut cel, &mut pc, t + Duration::from_secs(2));
        assert_eq!(cel.recebido, None);
        assert!(cel.situacao.is_empty());
    }
}
