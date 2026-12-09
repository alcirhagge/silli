//! Conexões salvas na tela inicial: cartões com prévia, nome próprio e pastas.

use crate::papel;
use crate::recentes::{self, Recente};
use crate::tema::{self, icone, principal, rotulo, secundario, subtitulo, titulo};
use eframe::egui;
use silli_ponto::formata_codigo;
use std::collections::{HashMap, HashSet};

/// Largura mínima e máxima do cartão, e o espaço entre eles.
/// Altura de uma linha da lista (o kit pede 64 px no Windows).
const LINHA: f32 = 62.0;
/// Largura da prévia do papel de parede, à esquerda da linha.
const PREVIA: f32 = 96.0;
/// Abaixo disso a linha não mostra o código à direita (ele vai para baixo do nome).
const LINHA_LARGA: f32 = 560.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Acao {
    Conectar(u32),
    Renomear(u32, String),
    /// Pasta vazia = "Sem pasta".
    Mover(u32, String),
    Esquecer(u32),
    /// Cria a pasta e, se veio do "Mover" de uma conexão, já a coloca nela.
    NovaPasta(String, Option<u32>),
    RenomearPasta(String, String),
    ApagarPasta(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Edicao {
    Nome(u32),
    NovaPasta(Option<u32>),
    Pasta(String),
}

#[derive(Default)]
pub struct Conexoes {
    pastas: Vec<String>,
    /// Pastas recolhidas (em minúsculas), até fechar o programa.
    fechadas: HashSet<String>,
    edicao: Option<Edicao>,
    texto: String,
    focar: bool,
    previas: HashMap<u32, Option<egui::TextureHandle>>,
}

pub fn nome(r: &Recente) -> &str {
    if r.apelido.is_empty() {
        &r.nome
    } else {
        &r.apelido
    }
}

impl Conexoes {
    pub fn nova(lista: &[Recente]) -> Self {
        Self {
            pastas: recentes::carrega_pastas(lista),
            ..Default::default()
        }
    }

    /// Chegou uma prévia nova desse PC: carrega de novo na próxima vez que desenhar.
    pub fn renova_previa(&mut self, codigo: u32) {
        self.previas.remove(&codigo);
    }

    fn edita(&mut self, edicao: Edicao, texto: &str) {
        self.edicao = Some(edicao);
        self.texto = texto.to_string();
        self.focar = true;
    }

    /// Campo com Salvar e Cancelar (Enter e Esc também). Some(texto) = salvar.
    fn campo(&mut self, ui: &mut egui::Ui, nome: &str, dica: &str) -> Option<String> {
        let largura = ui.available_width().min(tema::FORMULARIO);
        let editor = egui::TextEdit::singleline(&mut self.texto)
            .hint_text(dica.to_string())
            .char_limit(80)
            .desired_width(largura);
        let r = tema::campo(ui, nome, editor, None);
        if std::mem::take(&mut self.focar) {
            r.request_focus();
            r.scroll_to_me(None);
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let (mut salvar, mut cancelar) = (enter, esc);
        ui.horizontal_wrapped(|ui| {
            salvar |= ui.add(principal("Salvar")).clicked();
            cancelar |= ui.add(secundario("Cancelar")).clicked();
        });
        if salvar || cancelar {
            self.edicao = None;
        }
        salvar.then(|| std::mem::take(&mut self.texto))
    }

    /// `conectando`: já há uma tentativa em andamento; não deixa começar outra.
    pub fn mostra(
        &mut self,
        ui: &mut egui::Ui,
        lista: &[Recente],
        conectando: bool,
    ) -> Option<Acao> {
        let mut acao = None;
        let mut nova = false;
        let n = lista.len();
        let total = if n == 1 {
            "1 conexão".to_string()
        } else {
            format!("{n} conexões")
        };
        let estreita = ui.available_width() < tema::FORMULARIO;
        tema::linha(ui, |ui| {
            ui.label(tema::simbolo(
                icone::MONITOR_SMARTPHONE,
                tema::cor().principal,
            ));
            ui.add(egui::Label::new(titulo("Conexões salvas")).truncate());
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(direita, |ui| {
                let nome = if estreita { "" } else { "Nova pasta" };
                let botao = secundario(nome)
                    .icone(icone::FOLDER_PLUS)
                    .descricao("Nova pasta");
                nova = ui.add(botao).on_hover_text("Nova pasta").clicked();
                if !estreita {
                    ui.label(rotulo(&total));
                }
            });
        });
        if nova {
            self.edita(Edicao::NovaPasta(None), "");
        }
        if let Some(Edicao::NovaPasta(codigo)) = self.edicao.clone() {
            if let Some(nome) = self.campo(ui, "Nome da nova pasta", "Ex.: Trabalho") {
                acao = Some(Acao::NovaPasta(nome, codigo));
            }
        }
        let pastas = self.pastas.clone();
        for pasta in std::iter::once("").chain(pastas.iter().map(String::as_str)) {
            let dentro: Vec<&Recente> = lista
                .iter()
                .filter(|r| recentes::mesma_pasta(&r.pasta, pasta))
                .collect();
            if pasta.is_empty() && dentro.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            let aberta = ui
                .push_id(("pasta", pasta.to_lowercase()), |ui| {
                    self.titulo(ui, pasta, dentro.len(), &mut acao)
                })
                .inner;
            if !aberta {
                continue;
            }
            if dentro.is_empty() {
                let dica = "Pasta vazia. Use “Mover” em uma conexão para trazê-la.";
                ui.add(egui::Label::new(rotulo(dica)).wrap());
            }
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for r in dentro {
                    self.cartao(ui, r, conectando, &mut acao);
                }
            });
            ui.add_space(8.0);
        }
        acao
    }

    /// Linha da pasta. Devolve se ela está aberta.
    fn titulo(
        &mut self,
        ui: &mut egui::Ui,
        pasta: &str,
        n: usize,
        acao: &mut Option<Acao>,
    ) -> bool {
        let chave = pasta.to_lowercase();
        let mut aberta = !self.fechadas.contains(&chave);
        if !pasta.is_empty() && self.edicao == Some(Edicao::Pasta(pasta.to_string())) {
            if let Some(novo) = self.campo(ui, "Nome da pasta", pasta) {
                *acao = Some(Acao::RenomearPasta(pasta.to_string(), novo));
            }
            return aberta;
        }
        let nome = if pasta.is_empty() { "Sem pasta" } else { pasta };
        tema::linha(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (sinal, verbo) = if aberta {
                (icone::CHEVRON_DOWN, "Recolher")
            } else {
                (icone::CHEVRON_RIGHT, "Abrir")
            };
            let botao = tema::ferramenta("")
                .icone(sinal)
                .descricao(format!("{verbo} {nome}"));
            if ui.add(botao).clicked() {
                aberta = !aberta;
                if aberta {
                    self.fechadas.remove(&chave);
                } else {
                    self.fechadas.insert(chave);
                }
            }
            let pasta_icone = if aberta {
                icone::FOLDER_OPEN
            } else {
                icone::FOLDER
            };
            ui.label(tema::simbolo(pasta_icone, tema::cor().suave));
            ui.add(egui::Label::new(subtitulo(nome).color(tema::cor().suave)).truncate());
            ui.label(rotulo(format!("{n}")));
            if pasta.is_empty() {
                return;
            }
            let opcoes = tema::ferramenta("")
                .icone(icone::ELLIPSIS_VERTICAL)
                .descricao(format!("Opções da pasta {nome}"));
            tema::menu(ui, opcoes, |ui| {
                if ui.add(tema::acao(ui, "Renomear pasta")).clicked() {
                    self.edita(Edicao::Pasta(pasta.to_string()), pasta);
                    ui.close();
                }
                let apagar = ui
                    .add(tema::acao(ui, "Apagar pasta"))
                    .on_hover_text("As conexões não são apagadas: vão para “Sem pasta”.");
                if apagar.clicked() {
                    *acao = Some(Acao::ApagarPasta(pasta.to_string()));
                    ui.close();
                }
            });
        });
        aberta
    }

    /// Uma conexão salva numa linha: prévia, nome e detalhe, código, Conectar e o menu "⋮".
    fn cartao(
        &mut self,
        ui: &mut egui::Ui,
        r: &Recente,
        conectando: bool,
        acao: &mut Option<Acao>,
    ) {
        let larga = ui.available_width() >= LINHA_LARGA;
        let acesso = if r.senha.is_some() {
            "senha salva"
        } else {
            "pede aceite"
        };
        let quando = recentes::ha_quanto(r.quando);
        ui.push_id(r.codigo, |ui| {
            let moldura = tema::linha_de_lista().inner_margin(egui::Margin {
                left: 0,
                right: 10,
                top: 0,
                bottom: 0,
            });
            moldura.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(LINHA);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let previa = self.previa(ui, r, if larga { PREVIA } else { 64.0 });
                    if previa.double_clicked() && !conectando {
                        *acao = Some(Acao::Conectar(r.codigo));
                    }
                    previa.context_menu(|ui| self.menu_cartao(ui, r, acao));
                    let direita = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(direita, |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let mais = tema::ferramenta("")
                            .icone(icone::ELLIPSIS_VERTICAL)
                            .descricao(format!("Mais ações de {}", nome(r)));
                        tema::menu(ui, mais, |ui| self.menu_cartao(ui, r, acao))
                            .on_hover_text("Renomear, mover para uma pasta ou esquecer");
                        let conectar = secundario(if larga { "Conectar" } else { "" })
                            .icone(icone::ARROW_RIGHT)
                            .descricao("Conectar");
                        if ui.add_enabled(!conectando, conectar).clicked() {
                            *acao = Some(Acao::Conectar(r.codigo));
                        }
                        if larga {
                            ui.add_space(24.0);
                            ui.label(tema::codigo(formata_codigo(r.codigo)));
                        }
                        let esquerda = egui::Layout::left_to_right(egui::Align::Center);
                        ui.with_layout(esquerda, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                if self.edicao == Some(Edicao::Nome(r.codigo)) {
                                    ui.add_space(6.0);
                                    if let Some(novo) = self.campo(ui, "Nome da conexão", &r.nome)
                                    {
                                        *acao = Some(Acao::Renomear(r.codigo, novo));
                                    }
                                    ui.add_space(6.0);
                                } else {
                                    // Nome (20) + detalhe (17) + 2 de vão, no meio da linha.
                                    ui.add_space(((LINHA - 39.0) / 2.0).floor());
                                    ui.add(egui::Label::new(subtitulo(nome(r))).truncate());
                                    let detalhe = if larga {
                                        format!("{quando} · {acesso}")
                                    } else {
                                        format!("{} · {acesso}", formata_codigo(r.codigo))
                                    };
                                    ui.add(egui::Label::new(rotulo(detalhe)).truncate());
                                }
                            });
                        });
                    });
                });
            });
        });
    }

    /// Renomear, mover e esquecer: no botão "…" e no clique direito da prévia.
    fn menu_cartao(&mut self, ui: &mut egui::Ui, r: &Recente, acao: &mut Option<Acao>) {
        if ui.add(tema::acao(ui, "Renomear")).clicked() {
            self.edita(Edicao::Nome(r.codigo), nome(r));
            ui.close();
        }
        ui.add_space(4.0);
        ui.label(rotulo("Mover para"));
        for pasta in std::iter::once("").chain(self.pastas.iter().map(String::as_str)) {
            let aqui = recentes::mesma_pasta(&r.pasta, pasta);
            let nome = if pasta.is_empty() { "Sem pasta" } else { pasta };
            if tema::item(ui, aqui, nome).clicked() {
                if !aqui {
                    *acao = Some(Acao::Mover(r.codigo, pasta.to_string()));
                }
                ui.close();
            }
        }
        if ui.add(tema::acao(ui, "Criar outra pasta")).clicked() {
            self.edita(Edicao::NovaPasta(Some(r.codigo)), "");
            ui.close();
        }
        ui.separator();
        let esquecer = tema::acao(ui, "Esquecer").descricao(format!("Esquecer {}", nome(r)));
        let esquecer = ui
            .add(esquecer)
            .on_hover_text("Apaga a conexão, a senha salva e a prévia.");
        if esquecer.clicked() {
            *acao = Some(Acao::Esquecer(r.codigo));
            ui.close();
        }
    }

    fn previa(&mut self, ui: &mut egui::Ui, r: &Recente, largura: f32) -> egui::Response {
        let textura = self.previas.entry(r.codigo).or_insert_with(|| {
            let img = papel::abre(&std::fs::read(recentes::previa(r.codigo)).ok()?)?;
            let tamanho = [img.width() as usize, img.height() as usize];
            let cor = egui::ColorImage::from_rgba_unmultiplied(tamanho, img.as_raw());
            let nome = format!("previa-{}", r.codigo);
            Some(ui.ctx().load_texture(nome, cor, Default::default()))
        });
        // Só um atalho do mouse: pelo teclado existe o botão Conectar.
        let sentido = egui::Sense::CLICK;
        let (area, resposta) = ui.allocate_exact_size(egui::vec2(largura, LINHA), sentido);
        let cantos = egui::CornerRadius {
            nw: 11,
            sw: 11,
            ne: 0,
            se: 0,
        };
        if let Some(t) = textura {
            // Recorta o meio do papel de parede na proporção da prévia.
            let [w, h] = t.size().map(|v| v as f32);
            let quer = largura / LINHA;
            let uv = if w / h > quer {
                let sobra = (1.0 - quer * h / w) / 2.0;
                egui::Rect::from_min_max(egui::pos2(sobra, 0.0), egui::pos2(1.0 - sobra, 1.0))
            } else {
                let sobra = (1.0 - w / (quer * h)) / 2.0;
                egui::Rect::from_min_max(egui::pos2(0.0, sobra), egui::pos2(1.0, 1.0 - sobra))
            };
            egui::Image::new(&*t)
                .uv(uv)
                .corner_radius(cantos)
                .paint_at(ui, area);
            return resposta.on_hover_text("Dois cliques: conectar");
        }
        let p = ui.painter();
        let cores = tema::cor();
        p.rect_filled(area, cantos, cores.destaque);
        let letra = nome(r).chars().next().unwrap_or('?').to_uppercase();
        p.text(
            area.center(),
            egui::Align2::CENTER_CENTER,
            letra,
            tema::letra_grande(),
            cores.texto,
        );
        resposta.on_hover_text(
            "Dois cliques: conectar\n\
             O papel de parede aparece depois de conectar num PC com o silli atualizado e aberto.",
        )
    }

    /// Faz a mudança na memória. `Conectar` é com a tela. true = mudou alguma coisa.
    fn muda(&mut self, acao: &Acao, lista: &mut Vec<Recente>) -> bool {
        match acao {
            Acao::Conectar(_) => return false,
            Acao::Renomear(codigo, novo) => {
                for r in lista.iter_mut().filter(|r| r.codigo == *codigo) {
                    let novo = recentes::limpa_nome(novo);
                    // Vazio ou igual ao nome do PC = sem apelido (acompanha o nome do PC).
                    r.apelido = if novo == r.nome { String::new() } else { novo };
                }
            }
            Acao::Mover(codigo, pasta) => {
                for r in lista.iter_mut().filter(|r| r.codigo == *codigo) {
                    r.pasta = pasta.clone();
                }
            }
            Acao::Esquecer(codigo) => {
                // A pasta continua existindo mesmo que fique vazia.
                lista.retain(|r| r.codigo != *codigo);
                self.previas.remove(codigo);
            }
            Acao::NovaPasta(nome, codigo) => {
                let Some(pasta) = recentes::cria_pasta(&mut self.pastas, nome) else {
                    return false;
                };
                for r in lista.iter_mut().filter(|r| Some(r.codigo) == *codigo) {
                    r.pasta = pasta.clone();
                }
            }
            Acao::RenomearPasta(de, para) => {
                recentes::renomeia_pasta(&mut self.pastas, lista, de, para)
            }
            Acao::ApagarPasta(nome) => recentes::apaga_pasta(&mut self.pastas, lista, nome),
        }
        true
    }

    /// Faz a mudança e grava.
    pub fn aplica(&mut self, acao: &Acao, lista: &mut Vec<Recente>) -> std::io::Result<()> {
        if !self.muda(acao, lista) {
            return Ok(());
        }
        // Primeiro as pastas: se a segunda gravação falhar, nenhuma conexão aponta para o nada.
        recentes::salva_pastas(&self.pastas)?;
        recentes::salva(lista)?;
        if let Acao::Esquecer(codigo) = acao {
            let _ = std::fs::remove_file(recentes::previa(*codigo));
        }
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Tela {
        conexoes: Conexoes,
        lista: Vec<Recente>,
        acoes: Vec<Acao>,
        conectando: bool,
        pronta: bool,
    }

    fn conexao(codigo: u32, nome: &str, pasta: &str) -> Recente {
        Recente {
            codigo,
            nome: nome.into(),
            apelido: String::new(),
            pasta: pasta.into(),
            qualidade: 0,
            quando: 1,
            senha: None,
        }
    }

    /// Janela só na memória. As mudanças valem na lista, sem gravar nada no disco.
    fn abre(pastas: &[&str], lista: Vec<Recente>) -> Harness<'static, Tela> {
        abre_com(1000.0, pastas, lista)
    }

    fn abre_com(largura: f32, pastas: &[&str], lista: Vec<Recente>) -> Harness<'static, Tela> {
        let tela = Tela {
            conexoes: Conexoes {
                pastas: pastas.iter().map(|p| p.to_string()).collect(),
                ..Default::default()
            },
            lista,
            acoes: Vec::new(),
            conectando: false,
            pronta: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(largura, 1800.0))
            .build_ui_state(
                |ui, t: &mut Tela| {
                    // As letras só valem no quadro seguinte ao de `aplica`.
                    if !std::mem::replace(&mut t.pronta, true) {
                        tema::aplica(ui.ctx());
                        return;
                    }
                    if let Some(acao) = t.conexoes.mostra(ui, &t.lista, t.conectando) {
                        t.conexoes.muda(&acao, &mut t.lista);
                        t.acoes.push(acao);
                    }
                },
                tela,
            );
        h.run();
        h.run();
        h
    }

    fn clica(h: &mut Harness<'_, Tela>, rotulo: &str) {
        h.get_by_label(rotulo).click();
        h.run();
    }

    /// Abre o menu "…" e clica numa ação.
    fn no_menu(h: &mut Harness<'_, Tela>, menu: &str, rotulo: &str) {
        clica(h, menu);
        h.run();
        clica(h, rotulo);
    }

    /// Troca o texto do campo aberto.
    fn escreve(h: &mut Harness<'_, Tela>, texto: &str) {
        assert!(h.state().conexoes.edicao.is_some(), "nenhum campo aberto");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        h.event(egui::Event::Text(texto.into()));
        h.run();
    }

    #[test]
    fn renomeia_com_enter_e_cancela_com_esc() {
        let mut h = abre(&[], vec![conexao(606_330_449, "CASA-PC", "")]);
        no_menu(&mut h, "Mais ações de CASA-PC", "Renomear");
        escreve(&mut h, "PC de casa");
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(h.state().lista[0].apelido, "PC de casa");
        h.get_by_label("PC de casa");

        no_menu(&mut h, "Mais ações de PC de casa", "Renomear");
        escreve(&mut h, "outro");
        h.key_press(egui::Key::Escape);
        h.run();
        assert_eq!(h.state().lista[0].apelido, "PC de casa");
        assert_eq!(h.state().conexoes.edicao, None);

        no_menu(&mut h, "Mais ações de PC de casa", "Renomear");
        escreve(&mut h, " ");
        clica(&mut h, "Salvar");
        assert_eq!(h.state().lista[0].apelido, "", "vazio volta ao nome do PC");
        h.get_by_label("CASA-PC");
    }

    #[test]
    fn cria_pasta_move_renomeia_e_apaga() {
        let mut h = abre(&[], vec![conexao(1, "PC", "")]);
        clica(&mut h, "Nova pasta");
        escreve(&mut h, "Trabalho");
        clica(&mut h, "Salvar");
        h.get_by_label_contains("Pasta vazia");

        clica(&mut h, "Mais ações de PC");
        h.run();
        // O título da pasta também se chama "Trabalho"; o do menu é o botão.
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Trabalho")
            .click();
        h.run();
        assert_eq!(h.state().lista[0].pasta, "Trabalho");
        assert!(h.query_by_label("Sem pasta").is_none(), "grupo vazio some");

        no_menu(&mut h, "Opções da pasta Trabalho", "Renomear pasta");
        escreve(&mut h, "Escritório");
        clica(&mut h, "Salvar");
        assert_eq!(h.state().lista[0].pasta, "Escritório");
        assert_eq!(h.state().conexoes.pastas, ["Escritório"]);

        no_menu(&mut h, "Opções da pasta Escritório", "Apagar pasta");
        assert_eq!(h.state().lista[0].pasta, "");
        assert!(h.state().conexoes.pastas.is_empty());
        h.get_by_label("Sem pasta");
    }

    #[test]
    fn nova_pasta_pelo_menu_mover_ja_leva_a_conexao() {
        let mut h = abre(&[], vec![conexao(1, "PC", "")]);
        no_menu(&mut h, "Mais ações de PC", "Criar outra pasta");
        escreve(&mut h, "Casa");
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(h.state().lista[0].pasta, "Casa");
        assert_eq!(h.state().conexoes.pastas, ["Casa"]);
    }

    #[test]
    fn conectar_e_esquecer_atingem_o_cartao_certo() {
        let lista = vec![conexao(1, "A", "Casa"), conexao(2, "B", "Casa")];
        let mut h = abre(&["Casa"], lista);
        h.get_all_by_label("Conectar").nth(1).unwrap().click();
        h.run();
        assert_eq!(h.state().acoes, [Acao::Conectar(2)]);
        assert_eq!(h.state().lista.len(), 2);
        no_menu(&mut h, "Mais ações de A", "Esquecer A");
        assert_eq!(h.state().acoes.last(), Some(&Acao::Esquecer(1)));
        assert_eq!(h.state().lista.len(), 1);
        assert_eq!(h.state().lista[0].codigo, 2);
        assert_eq!(h.state().conexoes.pastas, ["Casa"]);
    }

    #[test]
    fn uma_conexao_por_linha_sem_sair_da_tela() {
        let longo = "Um nome bem comprido que não cabe inteiro na linha da lista de conexões";
        let lista: Vec<_> = (1..=5).map(|i| conexao(i, longo, "")).collect();
        for largura in [300.0, 500.0, 984.0] {
            let h = abre_com(largura, &[], lista.clone());
            let botoes: Vec<_> = h.get_all_by_label("Conectar").map(|b| b.rect()).collect();
            assert_eq!(botoes.len(), 5);
            assert!(botoes.iter().all(|r| r.right() <= largura), "{botoes:?}");
            // Cada conexão numa linha própria, uma abaixo da outra.
            assert!(
                botoes.windows(2).all(|par| par[1].top() >= par[0].bottom()),
                "em {largura}: {botoes:?}"
            );
        }
    }

    #[test]
    fn durante_uma_tentativa_nao_comeca_outra() {
        let mut h = abre(&[], vec![conexao(1, "PC", "")]);
        h.state_mut().conectando = true;
        h.run();
        clica(&mut h, "Conectar");
        assert!(h.state().acoes.is_empty());
        h.state_mut().conectando = false;
        h.run();
        clica(&mut h, "Conectar");
        assert_eq!(h.state().acoes, [Acao::Conectar(1)]);
    }

    #[test]
    fn pasta_recolhe_e_abre_pelo_teclado() {
        let mut h = abre(&["Casa"], vec![conexao(1, "PC", "Casa")]);
        h.get_by_label("Recolher Casa").focus();
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
        assert!(h.query_by_label("Conectar").is_none());
        h.key_press(egui::Key::Enter);
        h.run();
        h.get_by_label("Conectar");
    }
}
