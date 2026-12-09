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

/// Abaixo desta largura, a tela inicial empilha tudo numa coluna.
const INICIAL_ESTREITA: f32 = 760.0;
/// Largura máxima do conteúdo da tela inicial.
const LARGURA_UTIL: f32 = 1420.0;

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
        self.botao_chat_com(ui, false)
    }

    fn botao_chat_com(&mut self, ui: &mut egui::Ui, com_nome: bool) -> bool {
        let botao = ferramenta(if com_nome { "Chat" } else { "" })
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
        self.botao_arquivos_com(ui, false);
    }

    fn botao_arquivos_com(&mut self, ui: &mut egui::Ui, com_nome: bool) {
        let botao = ferramenta(if com_nome { "Arquivos" } else { "" })
            .icone(icone::PAPERCLIP)
            .descricao("Arquivos");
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
        let mostra_estado = |ui: &mut egui::Ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let p = tema::cor();
                ui.add(egui::Label::new(tema::nome_de_cartao(&nome, 15.0)).truncate())
                    .on_hover_text(status);
                let (cor, frase_estado) = if autenticada {
                    (p.conectado, "Conectado")
                } else {
                    (p.aviso, "Conectando…")
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (area, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(area.center(), 3.0, cor);
                    ui.label(egui::RichText::new(frase_estado).size(13.0).color(cor));
                });
            });
        };
        let folga = Folga::de(largura);
        if folga == Folga::Estreita {
            ui.horizontal_top(|ui| {
                self.marca(ui.ctx()).icone(ui, 36.0);
                mostra_estado(ui);
            });
            tema::linha(ui, |ui| {
                self.menu_mais(ui, folga, monitor, monitores);
                self.botao_encerrar(ui, false);
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(direita, |ui| self.botao_tema(ui));
            });
        } else {
            tema::linha(ui, |ui| {
                self.marca(ui.ctx()).logo(ui, 24.0);
                ui.add_space(6.0);
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                // Da direita para a esquerda: o que sobra fica para o nome, que encurta.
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

    /// Da direita para a esquerda (por isso a ordem ao contrário): sol/lua, Encerrar, Mais, tela
    /// cheia, qualidade, monitor e, na janela larga, som, arquivos e chat.
    fn acoes(&mut self, ui: &mut egui::Ui, folga: Folga, monitor: u8, monitores: u8) {
        ui.spacing_mut().item_spacing.x = 4.0;
        self.botao_tema(ui);
        tema::divisoria(ui);
        ui.add_space(4.0);
        self.botao_encerrar(ui, true);
        self.menu_mais(ui, folga, monitor, monitores);
        self.botao_tela_cheia(ui);
        self.menu_qualidade(ui);
        if monitores > 1 {
            self.menu_monitor(ui, monitor, monitores);
        }
        if folga == Folga::Ampla {
            tema::divisoria(ui);
            self.botao_som(ui);
            self.botao_arquivos_com(ui, true);
            if self.botao_chat_com(ui, true) {
                self.mouse_capturado = false;
            }
        }
    }

    /// Sol no escuro, lua no claro.
    fn botao_tema(&mut self, ui: &mut egui::Ui) {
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
    }

    /// `com_nome`: "Encerrar sessão"; sem, só o ícone (janela estreita).
    fn botao_encerrar(&mut self, ui: &mut egui::Ui, com_nome: bool) {
        let nome = if com_nome { "Encerrar sessão" } else { "" };
        let botao = tema::perigo(nome)
            .icone(icone::LOG_OUT)
            .descricao("Encerrar sessão");
        if ui
            .add(botao)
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
        let botao = ferramenta("Mais").descricao("Mais opções da sessão");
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
                    "Liberar mouse"
                } else {
                    "Capturar mouse"
                };
                let linha = ui.add(tema::acao(ui, mouse).icone(icone::MOUSE_POINTER_2));
                tema::atalho_no_item(ui, &linha, "Ctrl+Alt+L");
                if linha
                    .on_hover_text("Prende o cursor e envia movimento relativo (para jogos e 3D).")
                    .clicked()
                {
                    self.alterna_mouse(ui.ctx());
                    ui.close();
                }
                if ui
                    .add(tema::acao(ui, "Enviar Ctrl+Alt+Del").icone(icone::KEYBOARD))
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
        let novo = std::mem::replace(&mut self.pedido_focado, p.id) != p.id;
        tema::dialogo("pedido_de_acesso").show(ctx, |ui| {
            let cores = tema::cor();
            ui.set_width(368.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            ui.spacing_mut().item_spacing.y = 12.0;
            tema::placa_de_icone(ui, icone::USER_CHECK, cores.selecao, cores.principal);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let titulo = egui::RichText::new("Pedido de acesso")
                    .font(tema::letra_do_titulo(24.0))
                    .line_height(Some(30.0))
                    .color(cores.texto);
                ui.label(titulo);
                let quer =
                    texto("Este computador quer ver e controlar sua tela.").color(cores.suave);
                ui.add(egui::Label::new(quer).wrap());
            });
            egui::Frame::new()
                .fill(cores.fundo)
                .corner_radius(7)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(tema::simbolo(icone::MONITOR, cores.suave));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(egui::Label::new(subtitulo(&p.nome)).wrap());
                            let de = egui::RichText::new(p.de.to_string())
                                .font(tema::letra_do_codigo(12.0))
                                .color(cores.suave);
                            ui.label(de);
                        });
                    });
                });
            egui::Frame::new()
                .fill(cores.aviso_fundo)
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let i = egui::RichText::new(icone::INFO.to_string()).size(14.0);
                        ui.label(i.color(cores.aviso));
                        let nota = "Só aceite se reconhecer quem está pedindo.";
                        ui.add(egui::Label::new(rotulo(nota).color(cores.aviso)).wrap());
                    });
                });
            ui.label(rotulo("Sem resposta em 30 s, o pedido é recusado."));
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), direita, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(principal("Aceitar acesso").altura(40.0)).clicked() {
                    decisao = Some(true);
                }
                let recusar = ui.add(secundario("Recusar").altura(40.0));
                if novo {
                    recusar.request_focus();
                }
                if recusar.clicked() {
                    decisao = Some(false);
                }
            });
        });
        // Esc recusa.
        if decisao.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            decisao = Some(false);
        }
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

    /// Tela inicial (direção "código", escolhida pelo Alcir em 09/12/2026): barra do app; o cartão
    /// "Este PC" com o código grande e, ao lado, "Acessar outra tela"; embaixo, as conexões salvas
    /// em cartões, com as pastas em abas. Abaixo de 760 px, tudo empilha.
    pub(super) fn tela_inicial(&mut self, ui: &mut egui::Ui, aviso: &str) {
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        let tentativa = self.c.painel.lock().unwrap().tentativa;
        let janela = ui.available_width();
        let estreita = janela < INICIAL_ESTREITA;
        let topo = egui::Frame::new()
            .fill(tema::cor().superficie)
            .inner_margin(egui::Margin {
                left: if estreita { 15 } else { 24 },
                right: if estreita { 6 } else { 12 },
                top: 0,
                bottom: 0,
            });
        egui::Panel::top("topo")
            .frame(topo)
            .exact_size(if estreita { 44.0 } else { 48.0 })
            .show(ui, |ui| self.barra_de_cima(ui));
        if self.configuracoes && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.configuracoes = false;
        }
        let moldura = egui::Frame::new().fill(tema::cor().fundo);
        let lado = if estreita {
            14.0
        } else if janela < 1040.0 {
            24.0
        } else {
            40.0
        };
        let util = (janela - 2.0 * lado).min(LARGURA_UTIL);
        let (cima, baixo) = if estreita {
            (12.0, 12.0)
        } else if janela >= 1500.0 {
            (36.0, 30.0)
        } else {
            (26.0, 30.0)
        };
        if self.configuracoes {
            egui::CentralPanel::default().frame(moldura).show(ui, |ui| {
                let rolagem = egui::ScrollArea::vertical().auto_shrink(false);
                rolagem.show(ui, |ui| {
                    ui.add_space(cima);
                    centro(ui, util.min(1040.0), |ui| self.configuracoes(ui, &est));
                    ui.add_space(baixo);
                });
            });
            return;
        }
        egui::CentralPanel::default().frame(moldura).show(ui, |ui| {
            let rolagem = egui::ScrollArea::vertical().auto_shrink(false);
            rolagem.show(ui, |ui| {
                ui.add_space(cima);
                centro(ui, util, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if let Some((de, nome)) = &est.em_sessao {
                        self.alerta_de_acesso(ui, *de, nome, &est.encerrar);
                        ui.add_space(16.0);
                    }
                    if estreita {
                        self.cartao_este_pc(ui, &est, janela, true);
                        self.faixa_de_senhas(ui, &est);
                        ui.add_space(11.0);
                        self.acessar(ui, aviso, tentativa, true);
                        ui.add_space(9.0);
                    } else {
                        let vao = if janela < 1040.0 { 24.0 } else { 38.0 };
                        let esquerda = ((util - vao) * 1.55 / 2.55).floor();
                        let direita = util - vao - esquerda;
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = vao;
                            ui.vertical(|ui| {
                                ui.set_width(esquerda);
                                self.cartao_este_pc(ui, &est, janela, false);
                            });
                            ui.vertical(|ui| {
                                ui.set_width(direita);
                                ui.add_space(20.0);
                                self.acessar(ui, aviso, tentativa, false);
                            });
                        });
                        self.faixa_de_senhas(ui, &est);
                        ui.add_space(29.0);
                    }
                    self.conexoes_salvas(ui, tentativa == Tentativa::Conectando);
                    ui.add_space(baixo);
                });
            });
        });
    }

    /// Logo à esquerda; Configurações e sol/lua à direita.
    fn barra_de_cima(&mut self, ui: &mut egui::Ui) {
        let meio = egui::Layout::left_to_right(egui::Align::Center);
        ui.with_layout(meio, |ui| {
            self.marca(ui.ctx()).logo(ui, 26.0);
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(direita, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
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
                let config = ferramenta("")
                    .icone(icone::SETTINGS)
                    .descricao("Configurações")
                    .marcado(self.configuracoes);
                if ui.add(config).on_hover_text("Configurações").clicked() {
                    self.configuracoes = !self.configuracoes;
                }
            });
        });
    }

    /// O cartão "Este PC": degradê quente, contorno puxado para o âmbar, cantos de 13 px.
    fn cartao_este_pc(
        &mut self,
        ui: &mut egui::Ui,
        est: &EstadoAnfitriao,
        janela: f32,
        estreita: bool,
    ) {
        let p = tema::cor();
        let fundo = ui.painter().add(egui::Shape::Noop);
        let (margem, altura) = if estreita {
            (egui::Margin::symmetric(14, 12), 0.0)
        } else if janela < 1040.0 {
            (egui::Margin::symmetric(18, 22), 294.0)
        } else if janela < 1500.0 {
            (egui::Margin::symmetric(28, 22), 294.0)
        } else {
            (egui::Margin::symmetric(32, 26), 314.0)
        };
        let r = egui::Frame::new().inner_margin(margem).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if altura > 0.0 {
                ui.set_min_height(altura - 2.0 * f32::from(margem.top) - 2.0);
            }
            self.este_pc(ui, est, janela, estreita);
        });
        let area = r.response.rect;
        let cantos = egui::CornerRadius::same(13);
        let forma = tema::degrade(area, cantos, p.placa_inicio, p.placa_final, 125.0);
        ui.painter().set(fundo, forma);
        ui.painter().rect_stroke(
            area,
            cantos,
            egui::Stroke::new(1.0, p.placa_borda),
            egui::StrokeKind::Inside,
        );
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

    /// O código deste PC, grande, e como ele recebe acesso.
    fn este_pc(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao, janela: f32, estreita: bool) {
        let p = tema::cor();
        ui.spacing_mut().item_spacing.y = 0.0;
        let travado = anfitriao::tentativas_recentes(&est.falhas) >= anfitriao::MAX_FALHAS;
        let (selo, cor_selo, fundo_selo) = if travado {
            (
                "Acesso por senha bloqueado".to_string(),
                p.erro,
                p.perigo_fundo,
            )
        } else if est.anfitriao_ativo {
            let s = if est.situacao.is_empty() {
                "Pronto para receber acesso".to_string()
            } else {
                frase(&est.situacao)
            };
            (s, p.conectado, p.conectado_fundo)
        } else {
            let s = if est.situacao.is_empty() {
                "Iniciando…".to_string()
            } else {
                frase(&est.situacao)
            };
            (s, p.aviso, p.aviso_fundo)
        };
        tema::linha(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(tema::simbolo(icone::MONITOR, p.principal));
            let tamanho = if estreita { 19.0 } else { 23.0 };
            ui.label(tema::titulo_de_bloco("Este PC", tamanho));
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(direita, |ui| {
                tema::selo(ui, cor_selo, fundo_selo, selo, estreita);
            });
        });
        ui.add_space(if estreita { 9.0 } else { 26.0 });
        let tamanho_rotulo = if estreita { 13.0 } else { 14.0 };
        ui.label(
            egui::RichText::new("Seu código de acesso")
                .size(tamanho_rotulo)
                .color(p.suave),
        );
        ui.add_space(2.0);
        let codigo = (est.codigo > 0).then(|| formata_codigo(est.codigo));
        let tamanho = if estreita {
            (0.10 * janela).clamp(34.0, 56.0)
        } else {
            (0.061 * janela).clamp(44.0, 85.0)
        };
        let livre = ui.available_width();
        tema::codigo_grande(
            ui,
            codigo.as_deref().unwrap_or("··· ··· ···"),
            tamanho,
            livre,
        )
        .on_hover_text("Código deste PC: passe para quem vai acessar");
        ui.add_space(if estreita { 10.0 } else { 20.0 });
        let agora = ui.input(|i| i.time);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if let Some(codigo) = &codigo {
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
                    ui.ctx().copy_text(codigo.clone());
                    self.copiado_ate = agora + 2.0;
                }
                if copiado {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            }
            let (sinal, cor_sinal, frase_estado) = if est.senha_configurada {
                (icone::LOCK, p.suave, "Protegido por senha")
            } else {
                (
                    icone::USER_CHECK,
                    p.aviso,
                    "Cada acesso precisa ser aceito aqui",
                )
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                ui.label(
                    egui::RichText::new(sinal.to_string())
                        .size(14.0)
                        .color(cor_sinal),
                );
                ui.add(egui::Label::new(rotulo(frase_estado)).wrap());
            });
        });
        if !est.audio_status.is_empty() {
            ui.add_space(10.0);
            paragrafo(ui, rotulo(&est.audio_status));
        }
    }

    /// Senhas erradas neste PC: faixa de alerta embaixo da placa, com "Desbloquear agora" (ou
    /// "Zerar tentativas").
    fn faixa_de_senhas(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        let n = anfitriao::tentativas_recentes(&est.falhas);
        if n == 0 {
            return;
        }
        let p = tema::cor();
        let quem = if est.ultima_falha.is_empty() {
            String::new()
        } else {
            format!(" Última: {}.", est.ultima_falha)
        };
        let (tinta, fundo, titulo, corpo, botao) = if n >= anfitriao::MAX_FALHAS {
            (
                p.erro,
                p.perigo_fundo,
                "Acesso por senha bloqueado".to_string(),
                format!(
                    "{n} senhas erradas em 10 minutos.{quem} Se foi você ou alguém que você conhece, libere agora; senão, espere 10 minutos."
                ),
                "Desbloquear agora",
            )
        } else {
            let falta = anfitriao::MAX_FALHAS - n;
            let errada = if n == 1 {
                "senha errada"
            } else {
                "senhas erradas"
            };
            (
                p.aviso,
                p.aviso_fundo,
                format!("{n} {errada} nos últimos 10 minutos"),
                format!("Com mais {falta}, o acesso por senha trava por 10 minutos.{quem}"),
                "Zerar tentativas",
            )
        };
        ui.add_space(12.0);
        let sinal = icone::CIRCLE_ALERT;
        let liberar = tema::faixa_de_alerta(ui, tinta, fundo, sinal, &titulo, &corpo, |ui| {
            ui.add(secundario(botao).icone(icone::LOCK_OPEN)).clicked()
        });
        if liberar {
            if let Ok(mut e) = self.estado.lock() {
                if servico::instalado() {
                    e.desbloquear = true;
                }
                anfitriao::desbloqueia(&mut e);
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

    /// "Acessar outra tela": código e senha (um embaixo do outro; lado a lado na janela estreita),
    /// "Lembrar a senha" e Conectar.
    fn acessar(&mut self, ui: &mut egui::Ui, aviso: &str, tentativa: Tentativa, estreita: bool) {
        let p = tema::cor();
        let conectando = tentativa == Tentativa::Conectando;
        let senha_errada =
            tentativa == Tentativa::Falhou && aviso == aperto::texto_resposta(aperto::SENHA_ERRADA);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(tema::simbolo(icone::LOG_IN, p.principal));
            let tamanho = if estreita { 21.0 } else { 26.0 };
            ui.label(tema::titulo_de_bloco("Acessar outra tela", tamanho));
        });
        ui.add_space(if estreita { 8.0 } else { 19.0 });
        let altura = if estreita { 38.0 } else { 42.0 };
        let codigo = le_codigo(&self.campo_codigo);
        let mut enter = false;
        ui.add_enabled_ui(!conectando, |ui| {
            let erro_codigo = (self.codigo_conferido && codigo.is_none())
                .then_some("Digite os 9 números que aparecem no silli do outro PC.");
            let erro_senha = senha_errada.then_some("Senha incorreta. Confira e digite de novo.");
            let (r1, r2) = if estreita {
                let vao = 8.0;
                let livre = ui.available_width() - vao;
                let a = (livre * 0.45).floor();
                let b = livre - a;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = vao;
                    let r1 = ui
                        .vertical(|ui| {
                            ui.set_width(a);
                            self.campo_do_codigo(ui, altura, erro_codigo)
                        })
                        .inner;
                    let r2 = ui
                        .vertical(|ui| {
                            ui.set_width(b);
                            self.campo_da_senha(ui, altura, erro_senha)
                        })
                        .inner;
                    (r1, r2)
                })
                .inner
            } else {
                let r1 = self.campo_do_codigo(ui, altura, erro_codigo);
                ui.add_space(11.0);
                let r2 = self.campo_da_senha(ui, altura, erro_senha);
                (r1, r2)
            };
            if r1.changed() && codigo.is_none() {
                // Enquanto a pessoa digita, ainda não é erro.
                self.codigo_conferido = false;
            }
            if r1.lost_focus() {
                self.codigo_conferido = !self.campo_codigo.trim().is_empty();
            }
            enter = (r1.lost_focus() || r2.lost_focus())
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        ui.add_space(if estreita { 8.0 } else { 15.0 });
        // Janela bem fina: "Lembrar" numa linha e o botão na de baixo, à direita.
        if !conectando && ui.available_width() < 340.0 {
            ui.add_enabled_ui(!conectando, |ui| {
                tema::marcador(ui, &mut self.lembrar_senha, "Lembrar a senha neste PC");
            });
            ui.add_space(8.0);
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), altura), direita, |ui| {
                self.botoes_de_acesso(ui, codigo, enter, estreita, senha_errada);
            });
        } else {
            let tamanho = egui::vec2(ui.available_width(), altura);
            let meio = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(tamanho, meio, |ui| {
                if conectando {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    tema::progresso(ui, "Conectando…");
                    if ui.add(secundario("Cancelar")).clicked() {
                        let _ = self.tx_cmd.send(Cmd::Encerrar);
                    }
                    return;
                }
                ui.add_enabled_ui(!conectando, |ui| {
                    tema::marcador(ui, &mut self.lembrar_senha, "Lembrar a senha neste PC")
                    .on_hover_text(
                    "Protegida pelo Windows (DPAPI): só o seu usuário, neste PC, consegue usar.",
                );
                });
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(direita, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.botoes_de_acesso(ui, codigo, enter, estreita, senha_errada);
                });
            });
        }
        let avisos = |ui: &mut egui::Ui| ui.add_space(if conectando { 4.0 } else { 12.0 });
        match tentativa {
            Tentativa::Interrompida => {
                avisos(ui);
                tema::estado(ui, p.erro, "Conexão interrompida");
                paragrafo(
                    ui,
                    texto("O outro PC parou de responder. Confira a internet dos dois lados."),
                );
                ui.add_space(8.0);
                let botao = secundario("Tentar novamente").icone(icone::REFRESH_CW);
                if self.ultima_conexao.is_some() && ui.add(botao).clicked() {
                    if let Some((codigo, senha, lembrar)) = self.ultima_conexao.clone() {
                        self.conecta(codigo, senha, lembrar);
                    }
                }
            }
            // A senha errada já aparece no campo.
            Tentativa::Falhou if !senha_errada => {
                avisos(ui);
                tema::estado(ui, p.erro, frase(aviso));
            }
            Tentativa::Falhou => {}
            _ if !aviso.is_empty() => {
                avisos(ui);
                paragrafo(ui, rotulo(frase(aviso)));
            }
            _ => {}
        }
    }

    fn campo_do_codigo(
        &mut self,
        ui: &mut egui::Ui,
        altura: f32,
        erro: Option<&str>,
    ) -> egui::Response {
        let dica = egui::RichText::new("000 000 000").font(tema::letra_do_codigo(16.0));
        let editor = egui::TextEdit::singleline(&mut self.campo_codigo).hint_text(dica);
        let r = tema::campo_alto(
            ui,
            "Código do outro PC",
            None,
            editor,
            erro,
            true,
            altura,
            None,
        );
        if std::mem::take(&mut self.focar_codigo) {
            r.request_focus();
            r.scroll_to_me(None);
        }
        r
    }

    fn campo_da_senha(
        &mut self,
        ui: &mut egui::Ui,
        altura: f32,
        erro: Option<&str>,
    ) -> egui::Response {
        let editor = egui::TextEdit::singleline(&mut self.campo_senha)
            .password(!self.ver_senha)
            .hint_text("Sem senha, pede aceite");
        let olho = Some(&mut self.ver_senha);
        tema::campo_alto(
            ui,
            "Senha",
            Some("opcional"),
            editor,
            erro,
            false,
            altura,
            olho,
        )
    }

    /// Conectar ("Tentar de novo" depois de uma senha errada).
    fn botoes_de_acesso(
        &mut self,
        ui: &mut egui::Ui,
        codigo: Option<u32>,
        enter: bool,
        estreita: bool,
        senha_errada: bool,
    ) {
        let altura = if estreita { 38.0 } else { 42.0 };
        let nome = if senha_errada {
            "Tentar de novo"
        } else {
            "Conectar"
        };
        let mut botao = principal(nome).icone(icone::ARROW_RIGHT).altura(altura);
        if !estreita {
            botao = botao.largura(129.0);
        }
        let clicou = ui.add_enabled(codigo.is_some(), botao).clicked();
        if let Some(codigo) = codigo.filter(|_| clicou || enter) {
            let senha = self.campo_senha.trim().to_string();
            self.conecta(codigo, senha, self.lembrar_senha);
        }
    }

    /// Nenhuma conexão salva ainda: painel com o que vai aparecer ali e "Inserir código".
    fn primeiro_uso(&mut self, ui: &mut egui::Ui) {
        let p = tema::cor();
        let estreita = ui.available_width() < 700.0;
        tema::linha(ui, |ui| {
            let tamanho = if estreita { 21.0 } else { 26.0 };
            ui.label(tema::titulo_de_bloco("Conexões salvas", tamanho));
        });
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.superficie)
            .stroke(egui::Stroke::new(1.0, p.borda))
            .corner_radius(10)
            .inner_margin(20)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(212.0 - 42.0);
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.add_space(14.0);
                    tema::placa_de_icone(ui, icone::MONITOR, p.selecao, p.principal);
                    ui.add_space(4.0);
                    ui.label(tema::nome_de_cartao("Nenhuma conexão salva", 16.0));
                    let explica =
                        "Depois de se conectar a um PC, ele aparece aqui para você acessar de novo.";
                    ui.add(egui::Label::new(texto(explica).size(15.0).color(p.suave)).wrap());
                    ui.add_space(6.0);
                    let botao = secundario("Inserir código").icone(icone::LOG_IN);
                    if ui.add(botao).clicked() {
                        self.focar_codigo = true;
                    }
                });
            });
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
            self.primeiro_uso(ui);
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

    /// Configurações: Preferências e Sobre lado a lado (empilhados abaixo de 860 px).
    fn configuracoes(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        ui.spacing_mut().item_spacing.y = 0.0;
        tema::linha(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let voltar = secundario("")
                .icone(icone::CHEVRON_LEFT)
                .descricao("Voltar para as conexões");
            if ui.add(voltar).on_hover_text("Voltar (Esc)").clicked() {
                self.configuracoes = false;
            }
            ui.label(tema::titulo_de_bloco("Configurações", 26.0));
        });
        ui.add_space(20.0);
        let largura = ui.available_width();
        if largura >= 860.0 {
            let vao = 18.0;
            let esquerda = ((largura - vao) * 1.45 / 2.45).floor();
            let direita = largura - vao - esquerda;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = vao;
                ui.vertical(|ui| {
                    ui.set_width(esquerda);
                    self.preferencias(ui, est);
                });
                ui.vertical(|ui| {
                    ui.set_width(direita);
                    self.sobre(ui);
                });
            });
        } else {
            self.preferencias(ui, est);
            ui.add_space(16.0);
            self.sobre(ui);
        }
    }

    /// Aparência, a senha deste PC, texto copiado e sair do silli.
    fn preferencias(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        tema::painel_de_ajustes(ui, icone::SETTINGS, "Preferências", |ui| {
            tema::ajuste(ui, |ui| {
                ui.horizontal(|ui| {
                    tema::nome_do_ajuste(
                        ui,
                        "Aparência",
                        &["Tema da janela e dos controles da sessão."],
                    );
                    let direita = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(direita, |ui| {
                        let escuro = tema::escuro();
                        let opcoes = [(icone::MOON, "Escuro"), (icone::SUN, "Claro")];
                        if let Some(i) = tema::segmentos(ui, &opcoes, usize::from(!escuro)) {
                            tema::define_escuro(ui.ctx(), i == 0);
                        }
                    });
                });
            });
            tema::separador(ui);
            tema::ajuste(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                tema::nome_do_ajuste(
                    ui,
                    "Acesso a este PC",
                    &["Quem souber a senha pode entrar sem pedir aceite."],
                );
                self.senha_deste_pc(ui, est.senha_configurada);
            });
            tema::separador(ui);
            let mut sincroniza = self.clipboard_sync;
            tema::ajuste(ui, |ui| {
                ui.horizontal(|ui| {
                    tema::nome_do_ajuste(
                        ui,
                        "Texto copiado",
                        &["Ative nos dois PCs para sincronizar durante a sessão."],
                    );
                    let direita = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(direita, |ui| {
                        tema::chave(ui, &mut sincroniza, "Sincronizar texto durante a sessão")
                            .on_hover_text(
                                "Só envia texto com a sessão cifrada. Arquivos vão pela janela Arquivos.",
                            );
                    });
                });
                if !self.clipboard_status.is_empty() {
                    ui.add_space(6.0);
                    paragrafo(ui, rotulo(&self.clipboard_status));
                }
            });
            if sincroniza != self.clipboard_sync {
                self.define_sync_clipboard(sincroniza);
            }
            if self.fecha_minimiza {
                tema::separador(ui);
                let mut sair = false;
                tema::ajuste(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    tema::nome_do_ajuste(
                        ui,
                        "Fechar a janela",
                        &["Ao fechar a janela, o silli continua recebendo acessos."],
                    );
                    let botao = tema::perigo("Sair do silli")
                        .icone(icone::POWER)
                        .descricao("Sair do silli e parar de receber acessos");
                    sair = ui
                        .add(botao)
                        .on_hover_text("Este PC fica inacessível até abrir o silli de novo.")
                        .clicked();
                });
                if sair {
                    let ctx = ui.ctx().clone();
                    self.sai_do_silli(&ctx);
                }
            }
        });
    }

    /// Versão e atualizações, atalhos e segurança.
    fn sobre(&mut self, ui: &mut egui::Ui) {
        tema::painel_de_ajustes(ui, icone::INFO, "Sobre", |ui| {
            tema::ajuste(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                let status = self.atualizacao_status.clone();
                let versao = VERSAO.replace("Build", "build");
                ui.horizontal(|ui| {
                    let mut linhas = vec![versao.as_str()];
                    if !status.is_empty() {
                        linhas.push(status.as_str());
                    }
                    let botao = self.atualizacao_release.is_none();
                    ui.scope(|ui| {
                        let folga = if botao { 150.0 } else { 0.0 };
                        ui.set_max_width((ui.available_width() - folga).max(120.0));
                        tema::nome_do_ajuste(ui, "Atualizações", &linhas);
                    });
                    if botao {
                        let direita = egui::Layout::right_to_left(egui::Align::Center);
                        ui.with_layout(direita, |ui| {
                            let botao = secundario("Verificar agora").icone(icone::REFRESH_CW);
                            if ui.add_enabled(!self.atualizacao_ocupada, botao).clicked() {
                                self.verifica_atualizacao();
                            }
                        });
                    }
                });
                if let Some(release) = &self.atualizacao_release {
                    let tamanho = transferencia::bytes_humanos(release.tamanho);
                    paragrafo(
                        ui,
                        texto(format!(
                            "Nova versão {} · Build {} · {tamanho}",
                            release.versao, release.build
                        )),
                    );
                    let baixar = principal("Baixar e instalar").icone(icone::DOWNLOAD);
                    if ui.add_enabled(!self.atualizacao_ocupada, baixar).clicked() {
                        self.baixa_atualizacao();
                    }
                }
            });
            tema::separador(ui);
            tema::ajuste(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                tema::nome_do_ajuste(ui, "Atalhos na sessão", &[]);
                for (faz, tecla) in [
                    ("Tela cheia", "Ctrl+Alt+Enter"),
                    ("Próximo monitor", "Ctrl+Alt+M"),
                    ("Capturar ou soltar o mouse", "Ctrl+Alt+L"),
                ] {
                    ui.horizontal(|ui| {
                        let cor = tema::cor().texto;
                        ui.label(egui::RichText::new(faz).size(13.0).color(cor));
                        let direita = egui::Layout::right_to_left(egui::Align::Center);
                        ui.with_layout(direita, |ui| tema::tecla_de_atalho(ui, tecla));
                    });
                }
            });
            tema::separador(ui);
            tema::ajuste(ui, |ui| {
                tema::nome_do_ajuste(
                    ui,
                    "Segurança",
                    &[
                        "As sessões são criptografadas com X25519 e ChaCha20-Poly1305.",
                        "Os acessos ficam registrados neste PC.",
                    ],
                );
            });
        });
    }

    fn senha_deste_pc(&mut self, ui: &mut egui::Ui, senha_configurada: bool) {
        let mut salvar = None;
        if self.cfg.senha.is_empty() {
            paragrafo(
                ui,
                rotulo("Sem senha fixa agora: cada pedido precisa ser aceito aqui."),
            );
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let tem = !self.nova_senha_acesso.trim().is_empty();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 140.0).clamp(160.0, 310.0));
                let editor = egui::TextEdit::singleline(&mut self.nova_senha_acesso)
                    .password(!self.ver_nova_senha)
                    .hint_text("12 caracteres ou mais");
                let olho = Some(&mut self.ver_nova_senha);
                tema::campo_alto(ui, "Nova senha", None, editor, None, false, 40.0, olho);
            });
            ui.vertical(|ui| {
                // Na altura do campo, abaixo do rótulo.
                ui.add_space(23.0);
                let salva = ui.add_enabled(tem, principal("Salvar senha").altura(40.0));
                if salva.clicked() || (tem && enter && ui.memory(|m| m.focused().is_none())) {
                    salvar = Some(self.nova_senha_acesso.clone());
                }
            });
        });
        if senha_configurada || !self.cfg.senha.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !self.cfg.senha.is_empty() {
                    let (sinal, nome) = if self.mostrar_senha_atual {
                        (icone::EYE_OFF, "Esconder senha atual")
                    } else {
                        (icone::EYE, "Mostrar senha atual")
                    };
                    if ui.add(ferramenta(nome).icone(sinal)).clicked() {
                        self.mostrar_senha_atual = !self.mostrar_senha_atual;
                    }
                }
                if senha_configurada {
                    let remover = ferramenta("Remover senha")
                        .icone(icone::LOCK_OPEN)
                        .descricao("Remover a senha e exigir aceite");
                    if ui.add(remover).clicked() {
                        salvar = Some(String::new());
                    }
                }
            });
            if self.mostrar_senha_atual && !self.cfg.senha.is_empty() {
                let atual = egui::RichText::new(&self.cfg.senha)
                    .font(tema::letra_do_codigo(14.0))
                    .color(tema::cor().texto);
                ui.add(egui::Label::new(atual).selectable(true));
            }
        }
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        self.senhas_erradas(ui, &est);
        let cores = tema::cor();
        if !self.nova_senha_acesso.trim().is_empty() {
            tema::estado(
                ui,
                cores.aviso,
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
