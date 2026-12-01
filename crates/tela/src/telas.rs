//! O que aparece na janela: tela inicial, barra da sessão, menus e diálogos. Só desenha e repassa
//! cliques; cores, medidas e componentes vêm de `tema`.

use super::*;
use crate::tema::{self, principal, rotulo, secundario, subtitulo, texto, titulo};

/// Espaço entre blocos.
const BLOCO: f32 = 24.0;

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
            // `ui.columns` justifica o texto; aqui ele fica alinhado à esquerda.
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
                    if ui.add(secundario("×").descricao("Fechar")).clicked() {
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
        let r = ui.add(secundario("Chat").marcado(self.chat_aberto));
        if r.clicked() {
            self.chat_aberto = !self.chat_aberto;
            self.dono_chat = Some(r.id);
        }
        r.clicked()
    }

    fn botao_arquivos(&mut self, ui: &mut egui::Ui) {
        let r = ui.add(secundario("Arquivos").marcado(self.transfer_aberto));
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
                                .fill(tema::MANTEIGA)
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
            .add_enabled(!self.atualizacao_ocupada, secundario("Verificar agora"))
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

    /// Barra da sessão (a mesma na janela e na tela cheia). “Encerrar sessão” está sempre à vista.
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
                    tema::estado(ui, tema::CONECTADO, format!("Conectado a {nome}"));
                } else {
                    tema::estado(ui, tema::AMEIXA, "Conectando…");
                }
                paragrafo(ui, rotulo(&resumo));
            });
        };
        let ampla = largura >= 1100.0;
        if largura < tema::ESTREITA {
            ui.horizontal_top(|ui| {
                self.marca(ui.ctx()).icone(ui, 40.0);
                mostra_estado(ui);
            });
            ui.horizontal_wrapped(|ui| self.acoes_fixas(ui, false, monitor, monitores));
        } else {
            tema::linha(ui, |ui| {
                self.marca(ui.ctx()).icone(ui, 40.0);
                let direita = egui::Layout::right_to_left(egui::Align::Center);
                // Da direita para a esquerda: o que sobra fica para o estado, que quebra a linha.
                ui.with_layout(direita, |ui| {
                    self.acoes_fixas(ui, ampla, monitor, monitores);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), mostra_estado);
                });
            });
        }
        if self.mais_opcoes {
            self.mais_acoes(ui, ampla, monitor, monitores);
        }
        if !aviso.is_empty() {
            paragrafo(ui, texto(frase(&aviso)));
        }
    }

    fn acoes_fixas(&mut self, ui: &mut egui::Ui, ampla: bool, monitor: u8, monitores: u8) {
        if ui
            .add(principal("Encerrar sessão"))
            .on_hover_text("O X só minimiza enquanto a sessão está ativa.")
            .clicked()
        {
            let _ = self.tx_cmd.send(Cmd::Encerrar);
        }
        let mais = secundario("Mais opções").marcado(self.mais_opcoes);
        if ui.add(mais).clicked() {
            self.mais_opcoes = !self.mais_opcoes;
        }
        if ampla {
            self.menu_qualidade(ui);
            self.menu_monitor(ui, monitor, monitores);
            self.botao_tela_cheia(ui);
        }
    }

    fn mais_acoes(&mut self, ui: &mut egui::Ui, ampla: bool, monitor: u8, monitores: u8) {
        let audio_antes = self.audio_cfg;
        ui.horizontal_wrapped(|ui| {
            if !ampla {
                self.botao_tela_cheia(ui);
                self.menu_monitor(ui, monitor, monitores);
                self.menu_qualidade(ui);
            }
            self.botao_mouse(ui);
            if self.botao_chat(ui) {
                self.mouse_capturado = false;
            }
            self.botao_arquivos(ui);
            let ouvir = self.audio_cfg.ouvir;
            let nome = if ouvir {
                "Áudio ligado"
            } else {
                "Ouvir áudio"
            };
            if ui
                .add(secundario(nome).marcado(ouvir))
                .on_hover_text("O áudio começa desligado por privacidade.")
                .clicked()
            {
                self.audio_cfg.ouvir = !ouvir;
            }
            self.menu_opcoes(ui);
            self.menu_diagnostico(ui);
            if ui
                .add(secundario("Ctrl+Alt+Del"))
                .on_hover_text(
                    "O Windows e a política do outro PC decidem se a sequência é permitida.",
                )
                .clicked()
            {
                self.manda(Ev::Controle {
                    cmd: CMD_CTRL_ALT_DEL,
                    arg: 0,
                });
            }
        });
        if self.audio_cfg != audio_antes {
            let _ = self.tx_cmd.send(Cmd::Audio(self.audio_cfg));
        }
    }

    fn botao_tela_cheia(&mut self, ui: &mut egui::Ui) {
        let nome = if self.tela_cheia {
            "Sair da tela cheia"
        } else {
            "Tela cheia"
        };
        if ui
            .add(secundario(nome))
            .on_hover_text("Ctrl+Alt+Enter")
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.alterna_tela_cheia(&ctx);
        }
    }

    fn botao_mouse(&mut self, ui: &mut egui::Ui) {
        if self.mouse_capturado {
            let r = ui.add(secundario("Liberar mouse"));
            if r.on_hover_text("Ctrl+Alt+L").clicked() {
                self.mouse_capturado = false;
                self.captura_aviso_ate = 0.0;
                self.ultima_pos = None;
            }
        } else if ui
            .add(secundario("Capturar mouse"))
            .on_hover_text("Prende o cursor e envia movimento relativo. Ctrl+Alt+L libera.")
            .clicked()
        {
            self.mouse_capturado = true;
            self.captura_aviso_ate = ui.ctx().input(|i| i.time) + 3.0;
            self.ultima_pos = None;
            if self.tela_cheia {
                self.barra_ate = 0.0;
            }
        }
    }

    fn menu_monitor(&mut self, ui: &mut egui::Ui, monitor: u8, monitores: u8) {
        if monitores <= 1 {
            return;
        }
        let botao = secundario(format!("Monitor {}", monitor + 1));
        tema::menu(ui, botao, |ui| {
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
        })
        .on_hover_text("Ctrl+Alt+M: próximo monitor");
    }

    fn menu_opcoes(&mut self, ui: &mut egui::Ui) {
        let mut clipboard_sync = self.clipboard_sync;
        tema::menu(ui, secundario("Opções"), |ui| {
            ui.label(subtitulo("Áudio do outro PC"));
            ui.add_enabled_ui(self.audio_cfg.ouvir, |ui| {
                tema::marcador(ui, &mut self.audio_cfg.silenciar, "Silenciar o PC acessado")
                    .on_hover_text("O som de lá volta ao normal ao desligar o áudio ou sair.");
                ui.label(rotulo("Volume aqui"));
                let volume = egui::Slider::new(&mut self.audio_cfg.volume, 0.0..=1.0);
                let r = ui.add(volume);
                tema::mostra_foco(ui, &r);
            });
            let audio = self.c.painel.lock().unwrap().audio.clone();
            if !audio.is_empty() {
                paragrafo(ui, rotulo(audio));
            }
            ui.label(subtitulo("Texto copiado"));
            tema::marcador(ui, &mut clipboard_sync, "Sincronizar texto copiado").on_hover_text(
                "Só envia texto durante uma sessão cifrada; ative nos dois PCs. Arquivos usam a janela Arquivos.",
            );
            if !self.clipboard_status.is_empty() {
                paragrafo(ui, rotulo(&self.clipboard_status));
            }
            ui.label(subtitulo("Atualizações"));
            self.opcoes_atualizacao(ui);
        });
        if clipboard_sync != self.clipboard_sync {
            self.define_sync_clipboard(clipboard_sync);
        }
    }

    fn menu_diagnostico(&mut self, ui: &mut egui::Ui) {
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
        tema::menu(ui, secundario("Diagnóstico"), |ui| {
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
                paragrafo(ui, rotulo(format!("OpenGL: {erro}")).color(tema::ERRO));
            }
            let mut cpu = self.c.decoder_cpu.load(Ordering::Relaxed);
            if tema::marcador(ui, &mut cpu, "Decodificar pela CPU").changed() {
                self.c.decoder_cpu.store(cpu, Ordering::Relaxed);
            }
        });
    }

    fn menu_qualidade(&mut self, ui: &mut egui::Ui) {
        let (codigo, atual, confirmada, esperou) = {
            let p = self.c.painel.lock().unwrap();
            let esperou = p
                .qualidade_pedida
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(4));
            (p.codigo, p.qualidade, p.qualidade_confirmada, esperou)
        };
        let nome = qualidade::nivel(atual.into()).map_or("", |n| n.nome);
        let botao = match confirmada {
            Some(n) if n == atual => format!("Qualidade: {nome}"),
            _ if esperou => "Qualidade".into(),
            _ => format!("Qualidade: {nome}…"),
        };
        let mut escolhida = None;
        tema::menu(ui, secundario(botao), |ui| {
            if esperou && confirmada.is_none() {
                let aviso =
                    "Para trocar a qualidade, atualize o outro PC para o Build 19 ou mais novo.";
                paragrafo(ui, texto(aviso));
                return;
            }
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
            paragrafo(ui, rotulo(dica));
        });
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

    /// Tela inicial: o código deste PC e o formulário pra acessar outro.
    pub(super) fn tela_inicial(&mut self, ui: &mut egui::Ui, aviso: &str) {
        let est = self.estado.lock().map(|e| e.clone()).unwrap_or_default();
        let tentativa = self.c.painel.lock().unwrap().tentativa;
        let margem = if ui.available_width() < tema::ESTREITA {
            16
        } else {
            24
        };
        let moldura = egui::Frame::new().fill(tema::CREME).inner_margin(margem);
        egui::CentralPanel::default().frame(moldura).show(ui, |ui| {
            let rolagem = egui::ScrollArea::vertical().auto_shrink(false);
            rolagem.show(ui, |ui| {
                centro(ui, 2.0 * tema::FORMULARIO + BLOCO, |ui| {
                    ui.spacing_mut().item_spacing.y = BLOCO;
                    // Cada bloco volta ao espaçamento normal por dentro.
                    let bloco = |ui: &mut egui::Ui| ui.spacing_mut().item_spacing.y = 8.0;
                    self.marca(ui.ctx()).cabecalho(ui, VERSAO);
                    if let Some((de, nome)) = &est.em_sessao {
                        self.alerta_de_acesso(ui, *de, nome, &est.encerrar);
                    }
                    if ui.available_width() >= 800.0 {
                        ui.spacing_mut().item_spacing.x = BLOCO;
                        ui.columns(2, |col| {
                            for c in col.iter_mut() {
                                bloco(c);
                                c.spacing_mut().item_spacing.x = 8.0;
                            }
                            self.cartao_acessar(&mut col[0], aviso, tentativa);
                            self.cartao_este_pc(&mut col[1], &est);
                        });
                        ui.spacing_mut().item_spacing.x = 8.0;
                    } else {
                        centro(ui, tema::FORMULARIO, |ui| {
                            bloco(ui);
                            self.cartao_acessar(ui, aviso, tentativa);
                            ui.add_space(BLOCO - 8.0);
                            self.cartao_este_pc(ui, &est);
                        });
                    }
                    ui.scope(|ui| {
                        bloco(ui);
                        self.conexoes_salvas(ui, tentativa == Tentativa::Conectando);
                    });
                    ui.scope(|ui| {
                        bloco(ui);
                        self.rodape(ui);
                    });
                });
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
        tema::cartao().fill(tema::MANTEIGA).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            tema::estado(
                ui,
                tema::CONECTADO,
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

    fn cartao_acessar(&mut self, ui: &mut egui::Ui, aviso: &str, tentativa: Tentativa) {
        let conectando = tentativa == Tentativa::Conectando;
        let senha_errada =
            tentativa == Tentativa::Falhou && aviso == aperto::texto_resposta(aperto::SENHA_ERRADA);
        cartao(ui, |ui| {
            paragrafo(ui, titulo("Acessar outra tela"));
            let codigo = le_codigo(&self.campo_codigo);
            let mut enter = false;
            ui.add_enabled_ui(!conectando, |ui| {
                let erro = (self.codigo_conferido && codigo.is_none())
                    .then_some("Digite os 9 números que aparecem no silli do outro PC.");
                let editor = egui::TextEdit::singleline(&mut self.campo_codigo)
                    .hint_text("123 456 789")
                    .desired_width(f32::INFINITY);
                let r1 = tema::campo(ui, "Código do dispositivo", editor, erro);
                if r1.changed() && codigo.is_none() {
                    // Enquanto a pessoa digita, ainda não é erro.
                    self.codigo_conferido = false;
                }
                if r1.lost_focus() {
                    self.codigo_conferido = !self.campo_codigo.trim().is_empty();
                }
                let erro = senha_errada.then_some("Senha incorreta. Confira e digite de novo.");
                let editor = egui::TextEdit::singleline(&mut self.campo_senha)
                    .password(true)
                    .hint_text("Em branco: pedir para aceitarem")
                    .desired_width(f32::INFINITY);
                let r2 = tema::campo(ui, "Senha (opcional)", editor, erro);
                tema::marcador(ui, &mut self.lembrar_senha, "Lembrar a senha neste PC")
                    .on_hover_text(
                    "Protegida pelo Windows (DPAPI): só o seu usuário, neste PC, consegue usar.",
                );
                enter = (r1.lost_focus() || r2.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            let largura = ui.available_width();
            if conectando {
                ui.add_enabled(false, principal("Conectando…").largura(largura));
                if ui.add(secundario("Cancelar").largura(largura)).clicked() {
                    let _ = self.tx_cmd.send(Cmd::Encerrar);
                }
            } else {
                let botao = principal("Conectar").largura(largura);
                let clicou = ui.add_enabled(codigo.is_some(), botao).clicked();
                if let Some(codigo) = codigo.filter(|_| clicou || enter) {
                    let senha = self.campo_senha.trim().to_string();
                    self.conecta(codigo, senha, self.lembrar_senha);
                }
            }
            match tentativa {
                Tentativa::Interrompida => {
                    tema::estado(ui, tema::ERRO, "Conexão interrompida");
                    paragrafo(
                        ui,
                        texto("O outro PC parou de responder. Confira a internet dos dois lados."),
                    );
                    let botao = secundario("Tentar novamente").largura(largura);
                    if self.ultima_conexao.is_some() && ui.add(botao).clicked() {
                        if let Some((codigo, senha, lembrar)) = self.ultima_conexao.clone() {
                            self.conecta(codigo, senha, lembrar);
                        }
                    }
                }
                // A senha errada já aparece no campo.
                Tentativa::Falhou if !senha_errada => {
                    tema::estado(ui, tema::ERRO, frase(aviso));
                }
                Tentativa::Falhou => {}
                _ if !aviso.is_empty() => paragrafo(ui, texto(frase(aviso))),
                _ => {}
            }
        });
    }

    fn cartao_este_pc(&mut self, ui: &mut egui::Ui, est: &EstadoAnfitriao) {
        cartao(ui, |ui| {
            paragrafo(ui, titulo("Este PC"));
            ui.label(rotulo("Código deste PC"));
            ui.label(titulo(if est.codigo > 0 {
                formata_codigo(est.codigo)
            } else {
                "…".into()
            }));
            paragrafo(
                ui,
                texto(if est.senha_configurada {
                    "Protegido por senha."
                } else {
                    "Cada acesso precisa ser aceito aqui."
                }),
            );
            if !est.situacao.is_empty() {
                paragrafo(ui, rotulo(frase(&est.situacao)));
            }
            if !est.audio_status.is_empty() {
                paragrafo(ui, rotulo(&est.audio_status));
            }
            let botao = secundario("Opções de acesso").marcado(self.opcoes_abertas);
            if ui.add(botao).clicked() {
                self.opcoes_abertas = !self.opcoes_abertas;
            }
            if self.opcoes_abertas {
                self.opcoes_de_acesso(ui, est.senha_configurada);
            }
        });
    }

    fn opcoes_de_acesso(&mut self, ui: &mut egui::Ui, senha_configurada: bool) {
        let mut salvar = None;
        let mut clipboard_sync = self.clipboard_sync;
        ui.add_space(8.0);
        ui.label(subtitulo("Senha deste PC"));
        if self.cfg.senha.is_empty() {
            paragrafo(ui, texto("Sem senha fixa: cada pedido precisa ser aceito."));
        } else {
            tema::marcador(ui, &mut self.mostrar_senha_atual, "Mostrar a senha atual");
            if self.mostrar_senha_atual {
                paragrafo(ui, texto(&self.cfg.senha));
            }
        }
        let editor = egui::TextEdit::singleline(&mut self.nova_senha_acesso)
            .password(true)
            .desired_width(f32::INFINITY);
        tema::campo(ui, "Nova senha (12 caracteres ou mais)", editor, None);
        ui.horizontal_wrapped(|ui| {
            let tem = !self.nova_senha_acesso.trim().is_empty();
            if ui.add_enabled(tem, secundario("Salvar senha")).clicked() {
                salvar = Some(self.nova_senha_acesso.clone());
            }
            let remover = secundario("Remover senha e exigir aceite");
            if senha_configurada && ui.add(remover).clicked() {
                salvar = Some(String::new());
            }
        });
        if !self.aviso_opcoes.is_empty() {
            paragrafo(ui, texto(&self.aviso_opcoes));
        }
        ui.add_space(8.0);
        ui.label(subtitulo("Texto copiado"));
        tema::marcador(ui, &mut clipboard_sync, "Sincronizar durante a sessão").on_hover_text(
            "Só envia texto com a sessão cifrada. Ative nos dois PCs; arquivos vão pela janela Arquivos.",
        );
        if !self.clipboard_status.is_empty() {
            paragrafo(ui, rotulo(&self.clipboard_status));
        }
        if clipboard_sync != self.clipboard_sync {
            self.define_sync_clipboard(clipboard_sync);
        }
        if let Some(nova) = salvar {
            self.configura_senha_acesso(&nova);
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

    fn rodape(&mut self, ui: &mut egui::Ui) {
        ui.label(subtitulo("Atualizações"));
        ui.horizontal_wrapped(|ui| self.opcoes_atualizacao(ui));
        ui.add_space(8.0);
        for s in [
            "Na sessão: Ctrl+Alt+Enter = tela cheia · Ctrl+Alt+M = monitor · Ctrl+Alt+L = capturar ou soltar o mouse",
            "Sessões criptografadas (X25519 + ChaCha20-Poly1305) · acessos registrados neste PC",
        ] {
            paragrafo(ui, rotulo(s));
        }
        if !self.fecha_minimiza {
            return;
        }
        paragrafo(
            ui,
            rotulo("Fechar a janela só minimiza: o silli continua recebendo acesso."),
        );
        let sair = secundario("Sair do silli (este PC fica inacessível)");
        if ui.add(sair).clicked() {
            let parou = if servico::instalado() {
                servico::para(false)
            } else {
                Ok(())
            };
            if let Err(e) = parou {
                self.c.aviso(format!("não conseguiu parar o serviço: {e}"));
            } else {
                self.sair = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}
