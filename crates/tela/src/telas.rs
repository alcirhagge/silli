//! O que aparece na janela: tela inicial, barra da sessão, menus e diálogos. Só desenha e repassa
//! cliques; cores, medidas e componentes vêm de `tema`.

use super::*;
use crate::tema::{
    self, ferramenta, icone, principal, rotulo, secundario, subtitulo, texto, titulo,
};

/// Quanto da barra da sessão cabe à vista (o resto vai para o menu “Mais”).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Folga {
    /// Celular ou janela bem fina: só “Mais” e “Encerrar sessão”.
    Estreita,
    /// Monitor, qualidade e tela cheia à vista; chat, arquivos e som no “Mais”.
    Media,
    /// Tudo numa linha.
    Ampla,
}

impl Folga {
    pub(super) fn de(largura: f32) -> Self {
        if largura >= 1200.0 {
            Self::Ampla
        } else if largura >= tema::ESTREITA {
            Self::Media
        } else {
            Self::Estreita
        }
    }
}

/// Espaço entre blocos.
const BLOCO: f32 = 20.0;
/// A partir desta largura, "Este PC" e "Acessar outra tela" ficam lado a lado.
const LARGA: f32 = 900.0;
/// Largura do cartão "Este PC" quando fica ao lado.
const ESTE_PC: f32 = 360.0;

/// Os avisos da rede começam em minúscula; na tela, cada um é uma frase.
fn frase(s: &str) -> String {
    let mut letras = s.chars();
    match letras.next() {
        Some(l) => l.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

fn paragrafo(ui: &mut egui::Ui, t: egui::RichText) {
    ui.add(egui::Label::new(t).wrap());
}

/// Coluna centralizada com no máximo `largura`.
fn centro<R>(ui: &mut egui::Ui, largura: f32, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let livre = ui.available_rect_before_wrap();
    let largura = largura.min(livre.width());
    let x = livre.left() + ((livre.width() - largura) / 2.0).round();
    let area = egui::Rect::from_min_size(
        egui::pos2(x, livre.top()),
        egui::vec2(largura, livre.height()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.set_width(largura);
        f(ui)
    })
    .inner
}

fn cartao<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    tema::cartao()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Dentro do cartão, o espaço é o normal, mesmo entre blocos maiores.
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.vertical(f).inner
        })
        .inner
}

/// Janela solta sobre a tela, aberta abaixo de `topo` (a barra da sessão). Some(área) enquanto está aberta.
fn janela(
    ctx: &egui::Context,
    id: &'static str,
    nome: &str,
    largura: f32,
    topo: f32,
    aberta: &mut bool,
    f: impl FnOnce(&mut egui::Ui),
) -> Option<egui::Rect> {
    let cabe = ctx.content_rect().width() - 2.0 * 24.0 - 32.0;
    let r = egui::Window::new(nome)
        .id(egui::Id::unique(id))
        .title_bar(false)
        .frame(tema::painel())
        .resizable(false)
        .default_pos(egui::pos2(16.0, topo + 16.0))
        .show(ctx, |ui| {
            ui.set_width(largura.min(cabe));
            tema::linha(ui, |ui| {
                ui.label(subtitulo(nome));
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(direita, |ui| {
                    if ui
                        .add(tema::ferramenta("").icone(icone::X).descricao("Fechar"))
                        .clicked()
                    {
                        *aberta = false;
                    }
                });
            });
            f(ui);
        })?;
    Some(r.response.rect)
}

impl AppSilli {
    /// Pede a conexão e lembra dela (só na memória) para o “Tentar novamente”.
    fn conecta(&mut self, codigo: u32, senha: String, lembrar: bool) {
        self.ultima_conexao = Some((codigo, senha.clone(), lembrar));
        let _ = self.tx_cmd.send(Cmd::Conectar {
            codigo,
            senha,
            lembrar,
        });
    }

    /// Ao fechar uma janela, o foco volta para o botão que a abriu.
    fn devolve_foco(ctx: &egui::Context, dono: &mut Option<egui::Id>) {
        if let Some(id) = dono.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    fn botao_chat(&mut self, ui: &mut egui::Ui) -> bool {
        let botao = ferramenta("")
            .icone(icone::MESSAGE_SQUARE)
            .descricao("Chat");
        let r = ui
            .add(botao.marcado(self.chat_aberto))
            .on_hover_text("Chat da sessão");
        if r.clicked() {
            self.chat_aberto = !self.chat_aberto;
            self.dono_chat = Some(r.id);
        }
        r.clicked()
    }

    fn botao_arquivos(&mut self, ui: &mut egui::Ui) {
        let botao = ferramenta("").icone(icone::PAPERCLIP).descricao("Arquivos");
        let r = ui
            .add(botao.marcado(self.transfer_aberto))
            .on_hover_text("Enviar arquivos");
        if r.clicked() {
            self.transfer_aberto = !self.transfer_aberto;
            self.dono_arquivos = Some(r.id);
        }
    }

    pub(super) fn janela_chat(&mut self, ctx: &egui::Context) {
        if !self.chat_aberto {
            if self.chat_rect.take().is_some() {
                Self::devolve_foco(ctx, &mut self.dono_chat);
            }
            self.chat_input_focado = false;
            return;
        }
        let vendo = self.c.painel.lock().is_ok_and(|p| p.autenticada);
        let (linhas, ativo) = if vendo {
            let linhas = self.c.chat.lock().map(|l| l.clone()).unwrap_or_default();
            (linhas, true)
        } else {
            self.estado
                .lock()
                .map(|e| (e.chat.clone(), e.em_sessao.is_some()))
                .unwrap_or_default()
        };
        // Fora de uma sessão, mostra o que ficou da última em que este PC acessou outro.
        let linhas = if ativo {
            linhas
        } else {
            self.c.chat.lock().map(|l| l.clone()).unwrap_or_default()
        };
        let mut aberto = true;
        let mut focado = false;
        let mut enviar = false;
        let rascunho = &mut self.chat_input;
        let area = janela(
            ctx,
            "silli-chat",
            "Chat da sessão",
            360.0,
            self.base_da_barra,
            &mut aberto,
            |ui| {
                if !ativo {
                    paragrafo(
                        ui,
                        texto("O chat fica disponível durante uma sessão autenticada."),
                    );
                }
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for linha in &linhas {
                            let quem = if linha.local { "Você" } else { "Outro PC" };
                            let s = linha.quando % 86_400;
                            let hora = format!("{quem} {:02}:{:02}", s / 3600, (s / 60) % 60);
                            ui.label(rotulo(hora));
                            paragrafo(ui, texto(&linha.texto));
                        }
                    });
                ui.add_enabled_ui(ativo, |ui| {
                    let editor = egui::TextEdit::singleline(rascunho).desired_width(f32::INFINITY);
                    let campo = tema::campo(ui, "Mensagem", editor, None);
                    focado = campo.has_focus();
                    let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    enviar = ui.add(principal("Enviar mensagem")).clicked() || enter;
                });
            },
        );
        self.chat_aberto = aberto;
        self.chat_input_focado = focado && aberto;
        self.chat_rect = area;
        if enviar && ativo {
            let texto = std::mem::take(&mut self.chat_input);
            self.envia_chat(texto);
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    pub(super) fn janela_transferencia(&mut self, ctx: &egui::Context) {
        if !self.transfer_aberto {
            if std::mem::take(&mut self.arquivos_estava_aberta) {
                Self::devolve_foco(ctx, &mut self.dono_arquivos);
            }
            return;
        }
        self.arquivos_estava_aberta = true;
        let state = self.c.transferencias.lock().unwrap().estado();
        let mut aberto = true;
        let (mut enviar, mut aceitar, mut recusar, mut cancelar, mut limpar) =
            (false, false, false, false, false);
        janela(
            ctx,
            "silli-transfer-window",
            "Transferência de arquivos",
            400.0,
            self.base_da_barra,
            &mut aberto,
            |ui| {
                paragrafo(
                    ui,
                    texto(
                        "Os arquivos vão só na sessão cifrada, e o PC que recebe precisa aceitar.",
                    ),
                );
                if let Some(oferta) = &state.oferta {
                    let tamanho = transferencia::bytes_humanos(oferta.tamanho);
                    paragrafo(ui, subtitulo(format!("{} · {tamanho}", oferta.nome)));
                    ui.horizontal_wrapped(|ui| {
                        aceitar = ui.add(principal("Escolher destino e aceitar")).clicked();
                        recusar = ui.add(secundario("Recusar")).clicked();
                    });
                } else if state.ativa {
                    paragrafo(ui, texto(&state.texto));
                    if let Some((feito, total)) = state.progresso {
                        let fracao = if total == 0 {
                            0.0
                        } else {
                            feito as f32 / total as f32
                        };
                        ui.add(
                            egui::ProgressBar::new(fracao.clamp(0.0, 1.0))
                                .desired_height(24.0)
                                .fill(tema::cor().principal)
                                .show_percentage(),
                        );
                        paragrafo(ui, rotulo(format!("{feito} de {total} bytes")));
                    }
                    cancelar = ui.add(secundario("Cancelar transferência")).clicked();
                } else {
                    ui.horizontal_wrapped(|ui| {
                        enviar = ui.add(principal("Escolher arquivo")).clicked();
                        limpar = ui.add(secundario("Limpar aviso")).clicked();
                    });
                    if !state.texto.is_empty() {
                        paragrafo(ui, texto(&state.texto));
                    }
                }
            },
        );
        self.transfer_aberto = aberto;
        if limpar {
            self.c.transferencias.lock().unwrap().reset();
        }
        if enviar {
            if let Some(path) = dialog::abrir_arquivo() {
                let result = self.c.transferencias.lock().unwrap().iniciar_envio(&path);
                match result {
                    Ok(packet) => self.envia_extensao(packet),
                    Err(e) => self.c.aviso(e),
                }
            }
        }
        if aceitar {
            let nome = state
                .oferta
                .as_ref()
                .map(|o| o.nome.clone())
                .unwrap_or_default();
            if let Some(path) = dialog::salvar_como(&nome) {
                let result = { self.c.transferencias.lock().unwrap().aceitar(&path) };
                match result {
                    Ok(packet) => self.envia_extensao(packet),
                    Err(e) => self.c.aviso(e),
                }
            }
        }
        if recusar {
            let packet = { self.c.transferencias.lock().unwrap().rejeitar() };
            if let Some(packet) = packet {
                self.envia_extensao(packet);
            }
        }
        if cancelar {
            let packet = { self.c.transferencias.lock().unwrap().cancelar() };
            if let Some(packet) = packet {
                self.envia_extensao(packet);
            }
        }
    }

    fn opcoes_atualizacao(&mut self, ui: &mut egui::Ui) {
        // O botão vem abaixo do aviso, e não ao lado: assim os dois nunca ficam desalinhados.
        paragrafo(ui, texto(&self.atualizacao_status));
        if let Some(release) = &self.atualizacao_release {
            let tamanho = transferencia::bytes_humanos(release.tamanho);
            paragrafo(
                ui,
                texto(format!(
                    "Nova versão {} · Build {} · {tamanho}",
                    release.versao, release.build
                )),
            );
            let baixar = principal("Baixar e instalar");
            if ui.add_enabled(!self.atualizacao_ocupada, baixar).clicked() {
                self.baixa_atualizacao();
            }
        } else if ui
            .add_enabled(
                !self.atualizacao_ocupada,
                secundario("Verificar agora").icone(icone::REFRESH_CW),
            )
            .clicked()
        {
            self.verifica_atualizacao();
        }
    }

    // ------------------------------------------------------------ sessão

    /// Nome que a pessoa deu à conexão, o nome do PC ou, sem nenhum dos dois, o endereço.
    fn nome_do_outro(&self, par: SocketAddr) -> String {
        let codigo = self.c.painel.lock().unwrap().codigo;
        let lista = self.c.recentes.lock().unwrap();
        lista
            .iter()
            .find(|r| Some(r.codigo) == codigo)
            .map_or_else(|| par.to_string(), |r| conexoes::nome(r).to_string())
    }

    /// Barra da sessão (a mesma na janela e na tela cheia): uma linha só em tela de PC, com
    /// “Encerrar sessão” sempre à vista. O que não cabe vai para o menu “Mais”.
    pub(super) fn barra(
        &mut self,
        ui: &mut egui::Ui,
        monitor: u8,
        monitores: u8,
        par: SocketAddr,
        status: &str,
    ) {
        let largura = ui.available_width();
        let (autenticada, aviso) = {
            let p = self.c.painel.lock().unwrap();
            (p.autenticada, p.aviso.clone())
        };
        let nome = self.nome_do_outro(par);
        let resumo = status.split(" · ").take(3).collect::<Vec<_>>().join(" · ");
        let mostra_estado = |ui: &mut egui::Ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if autenticada {
                    tema::estado(ui, tema::cor().conectado, format!("Conectado a {nome}"));
                } else {
                    tema::estado(ui, tema::cor().texto, "Conectando…");
                }
                // Uma linha só: a barra não cresce em janela média; o texto inteiro aparece no mouse.
                ui.add(egui::Label::new(rotulo(&resumo)).truncate());
            });
        };
        let folga = Folga::de(largura);
        if folga == Folga::Estreita {
            ui.horizontal_top(|ui| {
                self.marca(ui.ctx()).icone(ui, 40.0);
                mostra_estado(ui);
            });
            tema::linha(ui, |ui| {
                self.menu_mais(ui, folga, monitor, monitores);
                self.botao_encerrar(ui);
            });
        } else {
            tema::linha(ui, |ui| {
                self.marca(ui.ctx()).icone(ui, 40.0);
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                // Da direita para a esquerda: o que sobra fica para o estado, que quebra a linha.
                ui.with_layout(direita, |ui| {
                    self.acoes(ui, folga, monitor, monitores);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), mostra_estado);
                });
            });
        }
        if !aviso.is_empty() {
            paragrafo(ui, texto(frase(&aviso)));
        }
    }

    /// Da direita para a esquerda (por isso a ordem ao contrário dentro dos grupos).
    fn acoes(&mut self, ui: &mut egui::Ui, folga: Folga, monitor: u8, monitores: u8) {
        self.botao_encerrar(ui);
        self.menu_mais(ui, folga, monitor, monitores);
        tema::grupo(ui, |ui| {
            self.botao_tela_cheia(ui);
            tema::divisoria(ui);
            self.menu_qualidade(ui);
            if monitores > 1 {
                tema::divisoria(ui);
                self.menu_monitor(ui, monitor, monitores);
            }
        });
        if folga == Folga::Ampla {
            tema::grupo(ui, |ui| {
                self.botao_som(ui);
                tema::divisoria(ui);
                self.botao_arquivos(ui);
                tema::divisoria(ui);
                if self.botao_chat(ui) {
                    self.mouse_capturado = false;
                }
            });
        }
    }

    fn botao_encerrar(&mut self, ui: &mut egui::Ui) {
        if ui
            .add(tema::perigo("Encerrar sessão").icone(icone::LOG_OUT))
            .on_hover_text("O X só minimiza enquanto a sessão está ativa.")
            .clicked()
        {
            let _ = self.tx_cmd.send(Cmd::Encerrar);
        }
    }

    fn botao_som(&mut self, ui: &mut egui::Ui) {
        let ouvir = self.audio_cfg.ouvir;
        let sinal = if ouvir {
            icone::VOLUME_2
        } else {
            icone::VOLUME_X
        };
        let botao = ferramenta("")
            .icone(sinal)
            .marcado(ouvir)
            .descricao("Ouvir o som do outro PC");
        let dica = if ouvir {
            "Ouvindo o som do outro PC. Volume e “silenciar lá” ficam em Mais."
        } else {
            "Ouvir o som do outro PC (começa desligado por privacidade)."
        };
        if ui.add(botao).on_hover_text(dica).clicked() {
            self.alterna_som();
        }
    }

    fn alterna_som(&mut self) {
        self.audio_cfg.ouvir = !self.audio_cfg.ouvir;
        let _ = self.tx_cmd.send(Cmd::Audio(self.audio_cfg));
    }

    /// Tudo o que não está à vista: em janela estreita também chat, arquivos, som, monitor e
    /// qualidade. Depois, o que se usa pouco: mouse, Ctrl+Alt+Del, ajustes, diagnóstico.
    fn menu_mais(&mut self, ui: &mut egui::Ui, folga: Folga, monitor: u8, monitores: u8) {
        // Só as fotos de teste ligam: fica aberto enquanto durar a cena (a janela muda de tamanho
        // nos primeiros quadros e o botão "Mais" muda de lugar).
        let abrir = self.abre_mais;
        let audio_antes = self.audio_cfg;
        let mut clipboard_sync = self.clipboard_sync;
        let botao = secundario("Mais").descricao("Mais opções da sessão");
        tema::menu_aberto(ui, botao.seta(), abrir, |ui| {
            let alto = (ui.ctx().content_rect().height() - 96.0).max(160.0);
            egui::ScrollArea::vertical().max_height(alto).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(340.0));
                if folga != Folga::Ampla {
                    let r = tema::item(ui, self.chat_aberto, "Chat");
                    if r.clicked() {
                        self.chat_aberto = !self.chat_aberto;
                        self.dono_chat = Some(r.id);
                        self.mouse_capturado = false;
                        ui.close();
                    }
                    let r = tema::item(ui, self.transfer_aberto, "Arquivos");
                    if r.clicked() {
                        self.transfer_aberto = !self.transfer_aberto;
                        self.dono_arquivos = Some(r.id);
                        ui.close();
                    }
                    if tema::item(ui, self.audio_cfg.ouvir, "Ouvir o som do outro PC").clicked() {
                        self.alterna_som();
                    }
                }
                if folga == Folga::Estreita {
                    if ui.add(tema::acao(ui, self.nome_tela_cheia())).clicked() {
                        let ctx = ui.ctx().clone();
                        self.alterna_tela_cheia(&ctx);
                        ui.close();
                    }
                    if monitores > 1 {
                        secao(ui, |ui| {
                            ui.label(subtitulo("Monitor"));
                        });
                        self.itens_monitor(ui, monitor, monitores);
                    }
                    secao(ui, |ui| {
                        ui.label(subtitulo("Qualidade"));
                    });
                    self.itens_qualidade(ui);
                    ui.separator();
                }
                let mouse = if self.mouse_capturado {
                    "Liberar mouse · Ctrl+Alt+L"
                } else {
                    "Capturar mouse · Ctrl+Alt+L"
                };
                if ui
                    .add(tema::acao(ui, mouse))
                    .on_hover_text("Prende o cursor e envia movimento relativo (para jogos e 3D).")
                    .clicked()
                {
                    self.alterna_mouse(ui.ctx());
                    ui.close();
                }
                if ui
                    .add(tema::acao(ui, "Enviar Ctrl+Alt+Del"))
                    .on_hover_text(
                        "O Windows e a política do outro PC decidem se a sequência é permitida.",
                    )
                    .clicked()
                {
                    self.manda(Ev::Controle {
                        cmd: CMD_CTRL_ALT_DEL,
                        arg: 0,
                    });
                    ui.close();
                }
                ui.separator();
                let audio = self.c.painel.lock().unwrap().audio.clone();
                secao(ui, |ui| {
                    ui.label(subtitulo("Som do outro PC"));
                    ui.add_enabled_ui(self.audio_cfg.ouvir, |ui| {
                        tema::marcador(ui, &mut self.audio_cfg.silenciar, "Silenciar o PC acessado")
                            .on_hover_text("O som de lá volta ao normal ao desligar o som ou sair.");
                        ui.horizontal(|ui| {
                            ui.label(rotulo("Volume aqui"));
                            let volume = egui::Slider::new(&mut self.audio_cfg.volume, 0.0..=1.0)
                                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                                .custom_parser(|t| {
                                    let t = t.trim().trim_end_matches('%').trim();
                                    t.parse::<f64>().ok().map(|v| v / 100.0)
                                });
                            let r = ui.add(volume);
                            tema::mostra_foco(ui, &r);
                        });
                    });
                    if !audio.is_empty() {
                        paragrafo(ui, rotulo(audio));
                    }
                });
                secao(ui, |ui| {
                    ui.label(subtitulo("Texto copiado"));
                    tema::marcador(ui, &mut clipboard_sync, "Sincronizar com o outro PC")
                        .on_hover_text(
                            "Só envia texto durante uma sessão cifrada; ative nos dois PCs. Arquivos usam a janela Arquivos.",
                        );
                    if !self.clipboard_status.is_empty() {
                        paragrafo(ui, rotulo(&self.clipboard_status));
                    }
                });
                ui.separator();
                secao(ui, |ui| {
                    egui::CollapsingHeader::new(subtitulo("Diagnóstico"))
                        .id_salt("diagnostico_sessao")
                        .show(ui, |ui| self.diagnostico(ui));
                    egui::CollapsingHeader::new(subtitulo("Atualizações"))
                        .id_salt("atualizacoes_sessao")
                        .show(ui, |ui| self.opcoes_atualizacao(ui));
                });
            });
        });
        if self.audio_cfg != audio_antes {
            let _ = self.tx_cmd.send(Cmd::Audio(self.audio_cfg));
        }
        if clipboard_sync != self.clipboard_sync {
            self.define_sync_clipboard(clipboard_sync);
        }
    }

    fn nome_tela_cheia(&self) -> &'static str {
        if self.tela_cheia {
            "Sair da tela cheia"
        } else {
            "Tela cheia"
        }
    }

    fn botao_tela_cheia(&mut self, ui: &mut egui::Ui) {
        if ui
            .add(
                ferramenta(self.nome_tela_cheia()).icone(if self.tela_cheia {
                    icone::MINIMIZE
                } else {
                    icone::MAXIMIZE
                }),
            )
            .on_hover_text("Ctrl+Alt+Enter")
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.alterna_tela_cheia(&ctx);
        }
    }

    fn alterna_mouse(&mut self, ctx: &egui::Context) {
        if self.mouse_capturado {
            self.mouse_capturado = false;
            self.captura_aviso_ate = 0.0;
            self.ultima_pos = None;
        } else {
            self.mouse_capturado = true;
            self.captura_aviso_ate = ctx.input(|i| i.time) + 3.0;
            self.ultima_pos = None;
            if self.tela_cheia {
                self.barra_ate = 0.0;
            }
        }
    }

    fn menu_monitor(&mut self, ui: &mut egui::Ui, monitor: u8, monitores: u8) {
        let botao = ferramenta(format!("Monitor {}", monitor + 1))
            .icone(icone::MONITOR)
            .seta();
        tema::menu(ui, botao, |ui| self.itens_monitor(ui, monitor, monitores))
            .on_hover_text("Ctrl+Alt+M: próximo monitor");
    }

    fn itens_monitor(&mut self, ui: &mut egui::Ui, monitor: u8, monitores: u8) {
        for i in 0..monitores {
            if tema::item(ui, i == monitor, format!("Monitor {}", i + 1)).clicked() {
                if i != monitor {
                    self.manda(Ev::Controle {
                        cmd: CMD_MONITOR,
                        arg: i as u16,
                    });
                }
                ui.close();
            }
        }
    }

    fn diagnostico(&mut self, ui: &mut egui::Ui) {
        let (par, status, host, video, entrada) = {
            let p = self.c.painel.lock().unwrap();
            (
                p.par,
                p.status.clone(),
                p.telemetria_host.clone(),
                p.video.clone(),
                p.telemetria_entrada.clone(),
            )
        };
        if let Some(par) = par {
            paragrafo(ui, rotulo(format!("PC remoto · {par}")));
        }
        paragrafo(ui, rotulo(status));
        for (nome, valor) in [
            ("Vídeo", video),
            ("Anfitrião", host),
            ("Mouse e teclado", entrada),
        ] {
            if !valor.is_empty() {
                paragrafo(ui, rotulo(format!("{nome} · {valor}")));
            }
        }
        if let Some(erro) = self.nv12.erro() {
            paragrafo(
                ui,
                rotulo(format!("OpenGL: {erro}")).color(tema::cor().erro),
            );
        }
        let mut cpu = self.c.decoder_cpu.load(Ordering::Relaxed);
        if tema::marcador(ui, &mut cpu, "Decodificar pela CPU").changed() {
            self.c.decoder_cpu.store(cpu, Ordering::Relaxed);
        }
    }

    fn rotulo_qualidade(&self) -> String {
        let p = self.c.painel.lock().unwrap();
        let esperou = p
            .qualidade_pedida
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(4));
        let nome = qualidade::nivel(p.qualidade.into()).map_or("", |n| n.nome);
        match p.qualidade_confirmada {
            Some(n) if n == p.qualidade => nome.into(),
            _ if esperou => "Qualidade".into(),
            _ => format!("{nome}…"),
        }
    }

    fn menu_qualidade(&mut self, ui: &mut egui::Ui) {
        let botao = ferramenta(self.rotulo_qualidade())
            .icone(icone::GAUGE)
            .descricao("Qualidade da imagem")
            .seta();
        tema::menu(ui, botao, |ui| self.itens_qualidade(ui));
    }

    fn itens_qualidade(&mut self, ui: &mut egui::Ui) {
        let (codigo, atual, confirmada, esperou) = {
            let p = self.c.painel.lock().unwrap();
            let esperou = p
                .qualidade_pedida
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(4));
            (p.codigo, p.qualidade, p.qualidade_confirmada, esperou)
        };
        if esperou && confirmada.is_none() {
            let aviso =
                "Para trocar a qualidade, atualize o outro PC para o Build 19 ou mais novo.";
            secao(ui, |ui| paragrafo(ui, texto(aviso)));
            return;
        }
        let mut escolhida = None;
        for (i, n) in qualidade::NIVEIS.iter().enumerate() {
            let linha = format!(
                "{} · {} Mbps · até uns {} MB/min",
                n.nome,
                n.mbps,
                n.mb_por_minuto()
            );
            if tema::item(ui, i == atual as usize, linha).clicked() {
                escolhida = Some(i as u8);
                ui.close();
            }
        }
        let dica =
            "Se travar ou gastar muita internet, escolha uma menor. A escolha fica salva para este PC.";
        secao(ui, |ui| paragrafo(ui, rotulo(dica)));
        let Some(n) = escolhida.filter(|&n| n != atual || confirmada != Some(n)) else {
            return;
        };
        self.manda(Ev::Controle {
            cmd: CMD_QUALIDADE,
            arg: n.into(),
        });
        // A confirmação anterior mostra que este PC sabe trocar: continua valendo.
        self.c.painel.lock().unwrap().troca_qualidade(n);
        let mut lista = self.c.recentes.lock().unwrap();
        if let Some(r) = lista.iter_mut().find(|r| Some(r.codigo) == codigo) {
            r.qualidade = n;
            let _ = recentes::salva(&lista);
        }
    }

    // ------------------------------------------------------------ pedido de acesso

    /// Alguém pediu pra entrar sem senha: pergunta (e traz a janela pra frente, uma vez por pedido).
    pub(super) fn pedido_de_acesso(&mut self, ctx: &egui::Context) {
        let pedido = self.estado.lock().ok().and_then(|e| e.pedido.clone());
        let Some(p) = pedido else {
            // Só quando o diálogo acabou de fechar.
            if std::mem::take(&mut self.pedido_aberto) {
                Self::devolve_foco(ctx, &mut self.foco_antes_do_pedido);
            }
            return;
        };
        if !self.pedido_aberto {
            self.pedido_aberto = true;
            self.foco_antes_do_pedido = ctx.memory(|m| m.focused());
        }
        if self.pedido_visto != p.id {
            self.pedido_visto = p.id;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Critical,
            ));
        }
        let mut decisao = None;
        tema::dialogo("pedido_de_acesso").show(ctx, |ui| {
            ui.set_width(420.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            paragrafo(ui, titulo("Pedido de acesso"));
            paragrafo(ui, subtitulo(&p.nome));
            paragrafo(ui, rotulo(format!("de {}", p.de)));
            paragrafo(ui, texto("Quer ver e controlar este computador."));
            paragrafo(
                ui,
                rotulo("Só aceite se você sabe quem é. Sem resposta em 30 s, o pedido é recusado."),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(principal("Aceitar acesso")).clicked() {
                    decisao = Some(true);
                }
                if ui.add(secundario("Recusar")).clicked() {
                    decisao = Some(false);
                }
            });
        });
        if let Some(d) = decisao {
            if let Ok(mut e) = self.estado.lock() {
                e.decisao = Some((p.id, d));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    // ------------------------------------------------------------ tela inicial

    /// Carregada na primeira vez que aparece.
    fn marca(&mut self, ctx: &egui::Context) -> &tema::Marca {
        self.marca.get_or_insert_with(|| tema::Marca::carrega(ctx))
    }

    /// Tela inicial: barra de cima, o código deste PC à esquerda e, no resto da largura, o
    /// formulário para acessar outro PC e as conexões salvas. Em janela estreita, tudo empilha.
    pub(super) fn tela_inicial(&mut self, ui: &mut egui::Ui, aviso: &str) {
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        let tentativa = self.c.painel.lock().unwrap().tentativa;
        let larga = ui.available_width() >= LARGA;
        let topo = tema::faixa().inner_margin(egui::Margin::symmetric(16, 8));
        egui::Panel::top("topo")
            .frame(topo)
            .show(ui, |ui| self.barra_de_cima(ui, larga));
        if self.configuracoes && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.configuracoes = false;
        }
        let margem = if larga { 24 } else { 16 };
        let moldura = egui::Frame::new()
            .fill(tema::cor().fundo)
            .inner_margin(margem);
        if self.configuracoes {
            egui::CentralPanel::default().frame(moldura).show(ui, |ui| {
                let rolagem = egui::ScrollArea::vertical().auto_shrink(false);
                rolagem.show(ui, |ui| {
                    centro(ui, 760.0, |ui| self.configuracoes(ui, &est));
                });
            });
            return;
        }
        egui::CentralPanel::default().frame(moldura).show(ui, |ui| {
            let rolagem = egui::ScrollArea::vertical().auto_shrink(false);
            rolagem.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = BLOCO;
                if let Some((de, nome)) = &est.em_sessao {
                    self.alerta_de_acesso(ui, *de, nome, &est.encerrar);
                }
                if larga {
                    self.dois_cartoes(ui, &est, aviso, tentativa);
                } else {
                    cartao(ui, |ui| self.este_pc(ui, &est));
                    cartao(ui, |ui| self.cartao_acessar(ui, aviso, tentativa, false));
                }
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.conexoes_salvas(ui, tentativa == Tentativa::Conectando);
                });
            });
        });
    }

    /// "Este PC" e "Acessar outra tela" lado a lado, sempre da mesma altura (a do mais alto no
    /// quadro anterior).
    fn dois_cartoes(
        &mut self,
        ui: &mut egui::Ui,
        est: &EstadoAnfitriao,
        aviso: &str,
        tentativa: Tentativa,
    ) {
        let id = ui.id().with("altura_dos_cartoes");
        let alvo: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
        let vao = 16.0;
        let borda = 2.0 * (tema::RESPIRO as f32 + 4.0) + 2.0;
        let mut maior = 0.0_f32;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = vao;
            let resto = ui.available_width() - ESTE_PC - vao;
            for (lado, largura) in [(0, ESTE_PC), (1, resto)] {
                let r = tema::cartao()
                    .inner_margin(tema::RESPIRO + 4)
                    .show(ui, |ui| {
                        ui.set_width(largura - borda);
                        let natural = ui
                            .vertical(|ui| {
                                if lado == 0 {
                                    self.este_pc(ui, est);
                                } else {
                                    self.cartao_acessar(ui, aviso, tentativa, true);
                                }
                            })
                            .response
                            .rect
                            .height();
                        ui.set_min_height(alvo);
                        natural
                    });
                if lado == 0 {
                    rota_decorativa(ui, r.response.rect);
                }
                maior = maior.max(r.inner);
            }
        });
        if (maior - alvo).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, maior));
            ui.ctx().request_repaint();
        }
    }

    fn barra_de_cima(&mut self, ui: &mut egui::Ui, larga: bool) {
        tema::linha(ui, |ui| {
            self.marca(ui.ctx()).logo(ui, 30.0);
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(direita, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let escuro = tema::escuro();
                let (sinal, dica) = if escuro {
                    (icone::SUN, "Usar as cores claras")
                } else {
                    (icone::MOON, "Usar as cores escuras")
                };
                let modo = ferramenta("").icone(sinal).descricao(dica);
                if ui.add(modo).on_hover_text(dica).clicked() {
                    tema::define_escuro(ui.ctx(), !escuro);
                }
                tema::divisoria(ui);
                let nome = if larga { "Configurações" } else { "" };
                let config = ferramenta(nome)
                    .icone(icone::SLIDERS_HORIZONTAL)
                    .descricao("Configurações")
                    .marcado(self.configuracoes);
                if ui.add(config).clicked() {
                    self.configuracoes = !self.configuracoes;
                }
            });
        });
    }

    fn alerta_de_acesso(
        &mut self,
        ui: &mut egui::Ui,
        de: SocketAddr,
        nome: &str,
        encerrar: &std::sync::atomic::AtomicBool,
    ) {
        let cores = tema::cor();
        tema::cartao().fill(cores.destaque).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            tema::estado(
                ui,
                cores.texto,
                format!("{nome} ({de}) está acessando este PC agora"),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.add(principal("Encerrar acesso")).clicked() {
                    encerrar.store(true, Ordering::Relaxed);
                }
                self.botao_chat(ui);
                self.botao_arquivos(ui);
            });
        });
    }

    /// O código deste PC e como ele recebe acesso.
    fn este_pc(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            ui.label(tema::simbolo(icone::MONITOR, tema::cor().principal));
            ui.label(titulo("Este PC"));
        });
        let codigo = (est.codigo > 0).then(|| formata_codigo(est.codigo));
        ui.label(tema::numero(codigo.as_deref().unwrap_or("…")))
            .on_hover_text("Código deste PC: passe para quem vai acessar");
        let (cor, frase_estado) = if est.senha_configurada {
            (tema::cor().conectado, "Protegido por senha")
        } else {
            (tema::cor().aviso, "Cada acesso precisa ser aceito aqui")
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (area, _) = ui.allocate_exact_size(egui::vec2(8.0, 20.0), egui::Sense::hover());
            ui.painter().circle_filled(area.center(), 3.5, cor);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(subtitulo(frase_estado));
                if !est.situacao.is_empty() {
                    ui.add(egui::Label::new(rotulo(frase(&est.situacao))).wrap());
                }
            });
        });
        if !est.audio_status.is_empty() {
            paragrafo(ui, rotulo(&est.audio_status));
        }
        self.senhas_erradas(ui, est);
        ui.add_space(4.0);
        let agora = ui.input(|i| i.time);
        if let Some(codigo) = codigo {
            let copiado = agora < self.copiado_ate;
            let (nome, sinal) = if copiado {
                ("Copiado", icone::CHECK)
            } else {
                ("Copiar código", icone::COPY)
            };
            let botao = secundario(nome)
                .icone(sinal)
                .descricao("Copiar o código deste PC");
            if ui.add(botao).clicked() {
                ui.ctx().copy_text(codigo);
                self.copiado_ate = agora + 2.0;
            }
            if copiado {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    /// Alguém errou a senha deste PC: mostra quantas vezes e, se travou, deixa liberar na hora.
    fn senhas_erradas(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        let n = anfitriao::tentativas_recentes(&est.falhas);
        if n == 0 {
            return;
        }
        let cores = tema::cor();
        let quem = if est.ultima_falha.is_empty() {
            String::new()
        } else {
            format!(" (última: {})", est.ultima_falha)
        };
        if n >= anfitriao::MAX_FALHAS {
            tema::estado(
                ui,
                cores.erro,
                format!("Acesso por senha travado: {n} senhas erradas em 10 minutos{quem}."),
            );
            paragrafo(
                ui,
                rotulo("Se foi você ou alguém que você conhece, libere aqui. Senão, espere 10 minutos."),
            );
        } else {
            let falta = anfitriao::MAX_FALHAS - n;
            tema::estado(
                ui,
                cores.erro,
                format!(
                    "{n} {} errada{} nos últimos 10 minutos{quem}. Com mais {falta}, o acesso por senha trava.",
                    if n == 1 { "senha" } else { "senhas" },
                    if n == 1 { "" } else { "s" },
                ),
            );
        }
        let rotulo_botao = if n >= anfitriao::MAX_FALHAS {
            "Desbloquear agora"
        } else {
            "Zerar tentativas"
        };
        if ui.add(secundario(rotulo_botao)).clicked() {
            if let Ok(mut e) = self.estado.lock() {
                if servico::instalado() {
                    e.desbloquear = true;
                }
                anfitriao::desbloqueia(&mut e);
            }
        }
    }

    fn cartao_acessar(
        &mut self,
        ui: &mut egui::Ui,
        aviso: &str,
        tentativa: Tentativa,
        larga: bool,
    ) {
        let conectando = tentativa == Tentativa::Conectando;
        let senha_errada =
            tentativa == Tentativa::Falhou && aviso == aperto::texto_resposta(aperto::SENHA_ERRADA);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(tema::simbolo(icone::LOG_IN, tema::cor().principal));
            ui.label(titulo("Acessar outra tela"));
        });
        ui.label(rotulo("Use o código do PC que você quer acessar."));
        ui.add_space(2.0);
        let codigo = le_codigo(&self.campo_codigo);
        if larga {
            // Código, senha, lembrar e Conectar numa linha; o botão na altura dos campos.
            let botao = 132.0;
            let lembrar = 96.0;
            let livre = ui.available_width() - botao - lembrar - 3.0 * 12.0;
            let campo = (livre / 2.0).clamp(160.0, 340.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let enter = self.campos_de_acesso(ui, Some(campo), conectando, senha_errada);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(tema::rotulo_de_campo(" "));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.add_enabled_ui(!conectando, |ui| {
                            tema::marcador(ui, &mut self.lembrar_senha, "Lembrar").on_hover_text(
                                "Lembrar a senha neste PC. Protegida pelo Windows (DPAPI): só o seu usuário, neste PC, consegue usar.",
                            )
                        });
                        self.botoes_de_acesso(ui, codigo, enter, conectando, None)
                    });
                });
            });
        } else {
            let enter = self.campos_de_acesso(ui, None, conectando, senha_errada);
            let largura = ui.available_width();
            self.botoes_de_acesso(ui, codigo, enter, conectando, Some(largura));
        }
        let largura = (!larga).then(|| ui.available_width());
        match tentativa {
            Tentativa::Interrompida => {
                tema::estado(ui, tema::cor().erro, "Conexão interrompida");
                paragrafo(
                    ui,
                    texto("O outro PC parou de responder. Confira a internet dos dois lados."),
                );
                let mut botao = secundario("Tentar novamente").icone(icone::REFRESH_CW);
                if let Some(l) = largura {
                    botao = botao.largura(l);
                }
                if self.ultima_conexao.is_some() && ui.add(botao).clicked() {
                    if let Some((codigo, senha, lembrar)) = self.ultima_conexao.clone() {
                        self.conecta(codigo, senha, lembrar);
                    }
                }
            }
            // A senha errada já aparece no campo.
            Tentativa::Falhou if !senha_errada => {
                tema::estado(ui, tema::cor().erro, frase(aviso));
            }
            Tentativa::Falhou => {}
            _ if !aviso.is_empty() => paragrafo(ui, texto(frase(aviso))),
            _ => {
                ui.add_space(4.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(tema::simbolo(icone::LOCK, tema::cor().suave));
                    ui.add(
                        egui::Label::new(rotulo(
                            "Sem a senha, a outra pessoa recebe um pedido de acesso.",
                        ))
                        .wrap(),
                    );
                });
            }
        }
    }

    /// Código, senha e "lembrar". `largura`: cada campo numa coluna desse tamanho (lado a lado).
    /// Devolve se a pessoa apertou Enter num dos campos.
    fn campos_de_acesso(
        &mut self,
        ui: &mut egui::Ui,
        largura: Option<f32>,
        conectando: bool,
        senha_errada: bool,
    ) -> bool {
        fn coluna<R>(
            ui: &mut egui::Ui,
            largura: Option<f32>,
            f: impl FnOnce(&mut egui::Ui) -> R,
        ) -> R {
            match largura {
                Some(l) => {
                    ui.vertical(|ui| {
                        ui.set_width(l);
                        f(ui)
                    })
                    .inner
                }
                None => f(ui),
            }
        }
        let codigo = le_codigo(&self.campo_codigo);
        let mut enter = false;
        ui.add_enabled_ui(!conectando, |ui| {
            let erro = (self.codigo_conferido && codigo.is_none())
                .then_some("Digite os 9 números que aparecem no silli do outro PC.");
            let r1 = coluna(ui, largura, |ui| {
                let editor = egui::TextEdit::singleline(&mut self.campo_codigo)
                    .hint_text("000 000 000")
                    .desired_width(f32::INFINITY);
                tema::campo_codigo(ui, "Código do outro PC", editor, erro)
            });
            if r1.changed() && codigo.is_none() {
                // Enquanto a pessoa digita, ainda não é erro.
                self.codigo_conferido = false;
            }
            if r1.lost_focus() {
                self.codigo_conferido = !self.campo_codigo.trim().is_empty();
            }
            let erro = senha_errada.then_some("Senha incorreta. Confira e digite de novo.");
            let r2 = coluna(ui, largura, |ui| {
                let editor = egui::TextEdit::singleline(&mut self.campo_senha)
                    .password(true)
                    .hint_text("Opcional: sem ela, pedem para aceitar")
                    .desired_width(f32::INFINITY);
                tema::campo(ui, "Senha", editor, erro)
            });
            if largura.is_none() {
                self.lembrar(ui);
            }
            enter = (r1.lost_focus() || r2.lost_focus())
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        enter
    }

    fn lembrar(&mut self, ui: &mut egui::Ui) {
        tema::marcador(ui, &mut self.lembrar_senha, "Lembrar a senha neste PC").on_hover_text(
            "Protegida pelo Windows (DPAPI): só o seu usuário, neste PC, consegue usar.",
        );
    }

    /// Conectar ou, durante a tentativa, "Conectando…" e Cancelar. `largura`: botões empilhados.
    fn botoes_de_acesso(
        &mut self,
        ui: &mut egui::Ui,
        codigo: Option<u32>,
        enter: bool,
        conectando: bool,
        largura: Option<f32>,
    ) {
        let tamanho = |b: tema::Botao| b.largura(largura.unwrap_or(132.0));
        if conectando {
            ui.add_enabled(false, tamanho(principal("Conectando…")));
            if ui.add(tamanho(secundario("Cancelar"))).clicked() {
                let _ = self.tx_cmd.send(Cmd::Encerrar);
            }
        } else {
            let botao = tamanho(principal("Conectar").icone(icone::ARROW_RIGHT));
            let clicou = ui.add_enabled(codigo.is_some(), botao).clicked();
            if let Some(codigo) = codigo.filter(|_| clicou || enter) {
                let senha = self.campo_senha.trim().to_string();
                self.conecta(codigo, senha, self.lembrar_senha);
            }
        }
    }

    fn conexoes_salvas(&mut self, ui: &mut egui::Ui, conectando: bool) {
        for codigo in std::mem::take(&mut *self.c.previas_novas.lock().unwrap()) {
            self.conexoes.renova_previa(codigo);
        }
        let lista = self
            .c
            .recentes
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        if lista.is_empty() {
            return;
        }
        match self.conexoes.mostra(ui, &lista, conectando) {
            Some(conexoes::Acao::Conectar(codigo)) => {
                if let Some(r) = lista.into_iter().find(|r| r.codigo == codigo) {
                    self.campo_codigo = formata_codigo(r.codigo);
                    self.campo_senha.clear();
                    let lembrar = r.senha.is_some();
                    self.conecta(r.codigo, r.senha.unwrap_or_default(), lembrar);
                }
            }
            Some(acao) => {
                let r = self
                    .conexoes
                    .aplica(&acao, &mut self.c.recentes.lock().unwrap());
                if let Err(e) = r {
                    self.c
                        .aviso(format!("não consegui salvar as conexões: {e}"));
                }
            }
            None => {}
        }
    }

    // ------------------------------------------------------------ configurações

    /// Tudo que não é do dia a dia: cores, senha deste PC, texto copiado, atualizações e atalhos.
    fn configuracoes(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        ui.spacing_mut().item_spacing.y = BLOCO;
        tema::linha(ui, |ui| {
            if ui
                .add(secundario("Voltar").icone(icone::CHEVRON_LEFT))
                .on_hover_text("Esc")
                .clicked()
            {
                self.configuracoes = false;
            }
            ui.add_space(4.0);
            ui.label(titulo("Configurações"));
        });
        fn secao(ui: &mut egui::Ui, nome: &str, f: impl FnOnce(&mut egui::Ui)) {
            cartao(ui, |ui| {
                ui.label(subtitulo(nome));
                f(ui);
            });
        }
        secao(ui, "Aparência", |ui| {
            ui.horizontal_wrapped(|ui| {
                let escuro = tema::escuro();
                if ui.add(secundario("Escuro").marcado(escuro)).clicked() && !escuro {
                    tema::define_escuro(ui.ctx(), true);
                }
                if ui.add(secundario("Claro").marcado(!escuro)).clicked() && escuro {
                    tema::define_escuro(ui.ctx(), false);
                }
            });
        });
        secao(ui, "Acesso a este PC", |ui| {
            self.senha_deste_pc(ui, est.senha_configurada)
        });
        let mut clipboard_sync = self.clipboard_sync;
        secao(ui, "Texto copiado", |ui| {
            tema::marcador(ui, &mut clipboard_sync, "Sincronizar durante a sessão").on_hover_text(
                "Só envia texto com a sessão cifrada. Ative nos dois PCs; arquivos vão pela janela Arquivos.",
            );
            if !self.clipboard_status.is_empty() {
                paragrafo(ui, rotulo(&self.clipboard_status));
            }
        });
        if clipboard_sync != self.clipboard_sync {
            self.define_sync_clipboard(clipboard_sync);
        }
        secao(ui, "Atualizações", |ui| {
            paragrafo(ui, rotulo(VERSAO));
            self.opcoes_atualizacao(ui);
        });
        secao(ui, "Atalhos na sessão", |ui| {
            egui::Grid::new("atalhos")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for (tecla, faz) in [
                        ("Ctrl+Alt+Enter", "Tela cheia"),
                        ("Ctrl+Alt+M", "Próximo monitor"),
                        ("Ctrl+Alt+L", "Capturar ou soltar o mouse"),
                    ] {
                        ui.label(subtitulo(tecla));
                        ui.label(texto(faz));
                        ui.end_row();
                    }
                });
        });
        secao(ui, "Segurança", |ui| {
            paragrafo(
                ui,
                texto("As sessões são criptografadas (X25519 + ChaCha20-Poly1305)."),
            );
            paragrafo(ui, texto("Os acessos ficam registrados neste PC."));
        });
        if self.fecha_minimiza {
            let mut sair = false;
            secao(ui, "Fechar o silli", |ui| {
                paragrafo(
                    ui,
                    texto("Fechar a janela só minimiza: o silli continua recebendo acesso."),
                );
                sair = ui
                    .add(
                        tema::perigo("Sair do silli (este PC fica inacessível)")
                            .icone(icone::POWER),
                    )
                    .clicked();
            });
            if sair {
                let ctx = ui.ctx().clone();
                self.sai_do_silli(&ctx);
            }
        }
    }

    fn senha_deste_pc(&mut self, ui: &mut egui::Ui, senha_configurada: bool) {
        let mut salvar = None;
        if self.cfg.senha.is_empty() {
            paragrafo(
                ui,
                texto("Sem senha fixa: cada pedido precisa ser aceito aqui."),
            );
        } else {
            paragrafo(ui, texto("Com a senha, o acesso entra sem pedir aceite."));
            tema::marcador(ui, &mut self.mostrar_senha_atual, "Mostrar a senha atual");
            if self.mostrar_senha_atual {
                paragrafo(ui, subtitulo(&self.cfg.senha));
            }
        }
        let editor = egui::TextEdit::singleline(&mut self.nova_senha_acesso)
            .password(true)
            .desired_width(f32::INFINITY);
        ui.scope(|ui| {
            ui.set_max_width(tema::FORMULARIO);
            tema::campo(ui, "Nova senha (12 caracteres ou mais)", editor, None);
        });
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal_wrapped(|ui| {
            let tem = !self.nova_senha_acesso.trim().is_empty();
            if ui.add_enabled(tem, principal("Salvar senha")).clicked()
                || (tem && enter && ui.memory(|m| m.focused().is_none()))
            {
                salvar = Some(self.nova_senha_acesso.clone());
            }
            let remover = secundario("Remover senha e exigir aceite");
            if senha_configurada && ui.add(remover).clicked() {
                salvar = Some(String::new());
            }
        });
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        self.senhas_erradas(ui, &est);
        let cores = tema::cor();
        if !self.nova_senha_acesso.trim().is_empty() {
            tema::estado(
                ui,
                cores.erro,
                "Senha nova ainda não salva: o PC continua com a anterior até você clicar em Salvar senha.",
            );
        } else if !self.aviso_opcoes.is_empty() {
            let cor = if self.senha_conferida {
                cores.conectado
            } else {
                cores.erro
            };
            tema::estado(ui, cor, &self.aviso_opcoes);
        }
        if let Some(nova) = salvar {
            self.configura_senha_acesso(&nova);
        }
    }

    fn sai_do_silli(&mut self, ctx: &egui::Context) {
        let parou = if servico::instalado() {
            servico::para(false)
        } else {
            Ok(())
        };
        if let Err(e) = parou {
            self.c.aviso(format!("não conseguiu parar o serviço: {e}"));
        } else {
            self.sair = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Bloco de menu que não é item (títulos, marcadores, controles): começa onde começa o texto dos
/// itens, com um respiro em cima.
fn secao(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    let margem = egui::Margin {
        left: 14,
        right: 8,
        top: 6,
        bottom: 2,
    };
    egui::Frame::new().inner_margin(margem).show(ui, f);
}

/// Fios diagonais no canto direito do cartão "Este PC" (a "rota" da marca). Só decoração.
fn rota_decorativa(ui: &egui::Ui, cartao: egui::Rect) {
    let cor = tema::cor().rota_decorativa;
    let area = egui::Rect::from_min_max(
        egui::pos2(cartao.right() - 120.0, cartao.top() + 1.0),
        egui::pos2(cartao.right() - 1.0, cartao.bottom() - 1.0),
    );
    let pintor = ui.painter().with_clip_rect(area);
    let traco = egui::Stroke::new(1.0, cor);
    for i in 0..6 {
        let x = area.right() - 14.0 - 14.0 * i as f32;
        let topo = area.top() + 10.0 + 6.0 * i as f32;
        let dobra = topo + 46.0;
        let pontos = vec![
            egui::pos2(x, topo),
            egui::pos2(x, dobra),
            egui::pos2(x - 90.0, dobra + 90.0),
            egui::pos2(x - 90.0, area.bottom() + 10.0),
        ];
        pintor.add(egui::Shape::line(pontos, traco));
    }
}
