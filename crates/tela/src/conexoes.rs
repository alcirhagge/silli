//! Conexões salvas na tela inicial: cartões com prévia, nome próprio e pastas.

use crate::papel;
use crate::recentes::{self, Recente};
use crate::tema::{self, icone, principal, rotulo, secundario};
use eframe::egui;
use silli_ponto::formata_codigo;
use std::collections::HashMap;

/// Vão entre os cartões.
const VAO: f32 = 12.0;
/// Até esta largura útil, 3 colunas; acima, 4 (o conteúdo para em 1420).
const TRES_COLUNAS: f32 = 960.0;
/// Abaixo disto, cartões pequenos em 2 colunas.
const ESTREITA: f32 = 700.0;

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
    edicao: Option<Edicao>,
    texto: String,
    focar: bool,
    previas: HashMap<u32, Option<egui::TextureHandle>>,
    /// Aba aberta: None = Todas; Some("") = Sem pasta; Some(nome) = a pasta.
    aba: Option<String>,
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

    /// Título, "Nova pasta", as pastas em abas e os cartões da aba aberta, em grade.
    /// `conectando`: já há uma tentativa em andamento; não deixa começar outra.
    pub fn mostra(
        &mut self,
        ui: &mut egui::Ui,
        lista: &[Recente],
        conectando: bool,
    ) -> Option<Acao> {
        let mut acao = None;
        let estreita = ui.available_width() < ESTREITA;
        let mut nova = false;
        ui.spacing_mut().item_spacing.y = 0.0;
        tema::linha(ui, |ui| {
            let tamanho = if estreita { 21.0 } else { 26.0 };
            ui.add(egui::Label::new(tema::titulo_de_bloco("Conexões salvas", tamanho)).truncate());
            let direita = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(direita, |ui| {
                let nome = if estreita { "" } else { "Nova pasta" };
                let botao = secundario(nome)
                    .icone(icone::FOLDER_PLUS)
                    .descricao("Nova pasta");
                nova = ui.add(botao).on_hover_text("Nova pasta").clicked();
            });
        });
        if nova {
            self.edita(Edicao::NovaPasta(None), "");
        }
        if let Some(Edicao::NovaPasta(codigo)) = self.edicao.clone() {
            ui.add_space(10.0);
            if let Some(nome) = self.campo(ui, "Nome da nova pasta", "Ex.: Trabalho") {
                acao = Some(Acao::NovaPasta(nome, codigo));
            }
        }
        // A aba aberta pode ter sumido (pasta apagada ou renomeada em outro lugar).
        if let Some(a) = &self.aba {
            let existe = a.is_empty() || self.pastas.iter().any(|p| recentes::mesma_pasta(p, a));
            if !existe {
                self.aba = None;
            }
        }
        ui.add_space(if estreita { 2.0 } else { 12.0 });
        self.abas(ui, lista, estreita, &mut acao);
        ui.add_space(if estreita { 5.0 } else { 10.0 });
        let dentro: Vec<&Recente> = lista
            .iter()
            .filter(|r| match &self.aba {
                None => true,
                Some(p) => recentes::mesma_pasta(&r.pasta, p),
            })
            .collect();
        if dentro.is_empty() {
            let dica = if self.aba.as_deref().is_some_and(|a| !a.is_empty()) {
                "Pasta vazia. Use “Mover”, no menu de uma conexão, para trazê-la."
            } else {
                "Nenhuma conexão nesta pasta."
            };
            ui.add_space(8.0);
            ui.add(egui::Label::new(rotulo(dica)).wrap());
            return acao;
        }
        let largura = ui.available_width();
        let vao = if estreita { 6.0 } else { VAO };
        let colunas = if estreita {
            2
        } else if largura < TRES_COLUNAS {
            3
        } else {
            4
        };
        let cada = ((largura - vao * (colunas - 1) as f32) / colunas as f32).floor();
        for (i, linha) in dentro.chunks(colunas).enumerate() {
            if i > 0 {
                ui.add_space(vao);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = vao;
                for r in linha {
                    self.cartao(ui, r, conectando, &mut acao, cada, estreita);
                }
            });
        }
        acao
    }

    /// Todas, cada pasta e Sem pasta. A pasta aberta ganha o "⋮" para renomear e apagar (também no
    /// clique direito da aba).
    fn abas(
        &mut self,
        ui: &mut egui::Ui,
        lista: &[Recente],
        estreita: bool,
        acao: &mut Option<Acao>,
    ) {
        if let Some(Edicao::Pasta(pasta)) = self.edicao.clone() {
            if let Some(novo) = self.campo(ui, "Nome da pasta", &pasta) {
                if self
                    .aba
                    .as_deref()
                    .is_some_and(|a| recentes::mesma_pasta(a, &pasta))
                {
                    self.aba = Some(novo.clone());
                }
                *acao = Some(Acao::RenomearPasta(pasta, novo));
            }
            ui.add_space(8.0);
        }
        let conta = |pasta: Option<&str>| match pasta {
            None => lista.len(),
            Some(p) => lista
                .iter()
                .filter(|r| recentes::mesma_pasta(&r.pasta, p))
                .count(),
        };
        let mut opcoes: Vec<(Option<String>, String)> = vec![(None, "Todas".into())];
        for p in &self.pastas {
            opcoes.push((Some(p.clone()), p.clone()));
        }
        if self.pastas.is_empty() || conta(Some("")) > 0 {
            opcoes.push((Some(String::new()), "Sem pasta".into()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(if estreita { 2.0 } else { 7.0 }, 6.0);
            for (pasta, nome) in opcoes {
                let atual = match (&self.aba, &pasta) {
                    (None, None) => true,
                    (Some(a), Some(p)) => recentes::mesma_pasta(a, p),
                    _ => false,
                };
                let n = conta(pasta.as_deref());
                let r = ui.push_id(("aba", nome.to_lowercase()), |ui| {
                    tema::aba(ui, &nome, n, atual, estreita)
                });
                let r = r.inner;
                if r.clicked() {
                    self.aba = pasta.clone();
                }
                let real = pasta.as_deref().is_some_and(|p| !p.is_empty());
                if real {
                    let p = pasta.clone().unwrap_or_default();
                    r.context_menu(|ui| self.menu_pasta(ui, &p, acao));
                    if atual {
                        let mais = tema::ferramenta("")
                            .icone(icone::ELLIPSIS_VERTICAL)
                            .descricao(format!("Opções da pasta {p}"));
                        tema::menu(ui, mais, |ui| self.menu_pasta(ui, &p, acao));
                    }
                }
            }
        });
    }

    fn menu_pasta(&mut self, ui: &mut egui::Ui, pasta: &str, acao: &mut Option<Acao>) {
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
    }

    /// Cartão de uma conexão salva: prévia em cima; nome e código; modo de acesso, a seta de
    /// Conectar e o "⋮".
    fn cartao(
        &mut self,
        ui: &mut egui::Ui,
        r: &Recente,
        conectando: bool,
        acao: &mut Option<Acao>,
        largura: f32,
        estreita: bool,
    ) {
        let p = tema::cor();
        // Prévia de 2,6 : 1 (4 : 1 na janela estreita) na largura interna do cartão.
        let proporcao = if estreita { 4.0 } else { 2.6 };
        let arte = ((largura - 2.0) / proporcao).round();
        let (lado, baixo) = if estreita { (3, 3) } else { (10, 7) };
        ui.push_id(r.codigo, |ui| {
            let moldura = egui::Frame::new()
                .fill(p.superficie)
                .stroke(egui::Stroke::new(1.0, p.borda))
                .corner_radius(10)
                .inner_margin(egui::Margin {
                    left: lado,
                    right: lado,
                    top: 0,
                    bottom: baixo,
                });
            moldura.show(ui, |ui| {
                let dentro = largura - 2.0 * (f32::from(lado) + 1.0);
                ui.set_width(dentro);
                ui.vertical(|ui| self.miolo(ui, r, conectando, acao, dentro, arte, lado, estreita));
            });
        });
    }

    /// O de dentro do cartão, de cima para baixo.
    #[allow(clippy::too_many_arguments)]
    fn miolo(
        &mut self,
        ui: &mut egui::Ui,
        r: &Recente,
        conectando: bool,
        acao: &mut Option<Acao>,
        dentro: f32,
        arte: f32,
        lado: i8,
        estreita: bool,
    ) {
        let p = tema::cor();
        let (senha, modo) = if r.senha.is_some() {
            (icone::LOCK, "Senha salva")
        } else {
            (icone::USER_CHECK, "Pede aceite")
        };
        {
            {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (area, resposta) =
                    ui.allocate_exact_size(egui::vec2(dentro, arte), egui::Sense::CLICK);
                let area = area.expand2(egui::vec2(f32::from(lado), 0.0));
                let resposta = self.previa(ui, r, area, estreita, resposta);
                if resposta.double_clicked() && !conectando {
                    *acao = Some(Acao::Conectar(r.codigo));
                }
                resposta.context_menu(|ui| self.menu_cartao(ui, r, acao));
                if self.edicao == Some(Edicao::Nome(r.codigo)) {
                    ui.add_space(8.0);
                    if let Some(novo) = self.campo(ui, "Nome da conexão", &r.nome) {
                        *acao = Some(Acao::Renomear(r.codigo, novo));
                    }
                    ui.add_space(4.0);
                } else {
                    let (nome_tam, codigo_tam) = if estreita { (15.0, 12.0) } else { (19.0, 13.0) };
                    ui.add_space(if estreita { 2.0 } else { 8.0 });
                    ui.horizontal(|ui| {
                        ui.add_space(if estreita { 4.0 } else { 3.0 });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = if estreita { 1.0 } else { 2.0 };
                            ui.add(
                                egui::Label::new(tema::nome_de_cartao(nome(r), nome_tam))
                                    .truncate(),
                            )
                            .on_hover_text(nome(r));
                            let codigo = egui::RichText::new(formata_codigo(r.codigo))
                                .font(tema::letra_do_codigo(codigo_tam))
                                .color(p.suave);
                            ui.add(egui::Label::new(codigo).truncate());
                        });
                    });
                }
                ui.add_space(if estreita { 0.0 } else { 3.0 });
                tema::linha(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = if estreita { 4.0 } else { 6.0 };
                    ui.add_space(3.0);
                    let letra = if estreita { 12.0 } else { 13.0 };
                    ui.label(
                        egui::RichText::new(senha.to_string())
                            .size(letra + 1.0)
                            .color(p.suave),
                    );
                    let quando = recentes::ha_quanto(r.quando);
                    ui.add(
                        egui::Label::new(egui::RichText::new(modo).size(letra).color(p.suave))
                            .truncate(),
                    )
                    .on_hover_text(format!("Última conexão: {quando}"));
                    let direita = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(direita, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let mais = tema::ferramenta("")
                            .icone(icone::ELLIPSIS_VERTICAL)
                            .descricao(format!("Mais ações de {}", nome(r)));
                        tema::menu(ui, mais, |ui| self.menu_cartao(ui, r, acao))
                            .on_hover_text("Renomear, mover para uma pasta ou esquecer");
                        let descricao = format!("Conectar a {}", nome(r));
                        let seta = ui.add_enabled_ui(!conectando, |ui| {
                            tema::seta_de_conectar(ui, &descricao)
                        });
                        if seta.inner.on_hover_text(descricao).clicked() {
                            *acao = Some(Acao::Conectar(r.codigo));
                        }
                    });
                });
            }
        }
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

    /// A prévia do papel de parede, cortada para encher `area` (cantos de cima redondos). Sem
    /// prévia: degradê com o ícone de monitor.
    fn previa(
        &mut self,
        ui: &mut egui::Ui,
        r: &Recente,
        area: egui::Rect,
        estreita: bool,
        resposta: egui::Response,
    ) -> egui::Response {
        let textura = self.previas.entry(r.codigo).or_insert_with(|| {
            let img = papel::abre(&std::fs::read(recentes::previa(r.codigo)).ok()?)?;
            let tamanho = [img.width() as usize, img.height() as usize];
            let cor = egui::ColorImage::from_rgba_unmultiplied(tamanho, img.as_raw());
            let nome = format!("previa-{}", r.codigo);
            Some(ui.ctx().load_texture(nome, cor, Default::default()))
        });
        let cantos = egui::CornerRadius {
            nw: 9,
            ne: 9,
            sw: 0,
            se: 0,
        };
        if let Some(t) = textura {
            // Recorta o meio do papel de parede (um pouco acima do centro) na proporção da prévia.
            let [w, h] = t.size().map(|v| v as f32);
            let quer = area.width() / area.height();
            let uv = if w / h > quer {
                let sobra = (1.0 - quer * h / w) / 2.0;
                egui::Rect::from_min_max(egui::pos2(sobra, 0.0), egui::pos2(1.0 - sobra, 1.0))
            } else {
                let fica = w / (quer * h);
                let topo = (1.0 - fica) * 0.46;
                egui::Rect::from_min_max(egui::pos2(0.0, topo), egui::pos2(1.0, topo + fica))
            };
            egui::Image::new(&*t)
                .uv(uv)
                .corner_radius(cantos)
                .paint_at(ui, area);
            return resposta.on_hover_text("Dois cliques: conectar");
        }
        let p = tema::cor();
        ui.painter()
            .add(tema::degrade(area, cantos, p.destaque, p.superficie, 145.0));
        if estreita {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                icone::MONITOR,
                egui::FontId::proportional(17.0),
                p.suave,
            );
        } else {
            let caixa = egui::Rect::from_center_size(area.center(), egui::vec2(58.0, 47.0));
            ui.painter().rect_stroke(
                caixa,
                9,
                egui::Stroke::new(1.0, p.contorno),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                caixa.center(),
                egui::Align2::CENTER_CENTER,
                icone::MONITOR,
                egui::FontId::proportional(27.0),
                p.suave,
            );
        }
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
        clica(&mut h, "Trabalho (0)");
        h.get_by_label_contains("Pasta vazia");
        clica(&mut h, "Todas (1)");

        clica(&mut h, "Mais ações de PC");
        h.run();
        // A aba também se chama "Trabalho (…)"; a do menu é o botão "Trabalho".
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Trabalho")
            .click();
        h.run();
        assert_eq!(h.state().lista[0].pasta, "Trabalho");
        assert!(
            h.query_by_label_contains("Sem pasta").is_none(),
            "aba vazia some"
        );

        clica(&mut h, "Trabalho (1)");
        no_menu(&mut h, "Opções da pasta Trabalho", "Renomear pasta");
        escreve(&mut h, "Escritório");
        clica(&mut h, "Salvar");
        assert_eq!(h.state().lista[0].pasta, "Escritório");
        assert_eq!(h.state().conexoes.pastas, ["Escritório"]);
        assert_eq!(
            h.state().conexoes.aba.as_deref(),
            Some("Escritório"),
            "a aba acompanha"
        );

        no_menu(&mut h, "Opções da pasta Escritório", "Apagar pasta");
        assert_eq!(h.state().lista[0].pasta, "");
        assert!(h.state().conexoes.pastas.is_empty());
        h.run();
        assert_eq!(
            h.state().conexoes.aba,
            None,
            "pasta apagada volta para Todas"
        );
        h.get_by_label("Sem pasta (1)");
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
        h.get_by_label("Conectar a B").click();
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
    fn cartoes_em_grade_sem_sair_da_tela() {
        let longo = "Um nome bem comprido que não cabe inteiro no cartão da conexão";
        let lista: Vec<_> = (1..=5).map(|i| conexao(i, longo, "")).collect();
        // Estreita: 2 colunas; até 960 px de área útil, 3; acima, 4.
        for (largura, colunas) in [(300.0, 2), (500.0, 2), (900.0, 3), (1200.0, 4)] {
            let h = abre_com(largura, &[], lista.clone());
            let botoes: Vec<_> = h
                .get_all_by_label_contains("Conectar a")
                .map(|b| b.rect())
                .collect();
            assert_eq!(botoes.len(), 5);
            assert!(botoes.iter().all(|r| r.right() <= largura), "{botoes:?}");
            let mut linhas: Vec<i32> = botoes.iter().map(|r| r.top().round() as i32).collect();
            linhas.dedup();
            assert_eq!(
                linhas.len(),
                5_usize.div_ceil(colunas),
                "em {largura}: {botoes:?}"
            );
            assert!(
                linhas.windows(2).all(|par| par[1] > par[0]),
                "em {largura}: {linhas:?}"
            );
        }
    }

    #[test]
    fn durante_uma_tentativa_nao_comeca_outra() {
        let mut h = abre(&[], vec![conexao(1, "PC", "")]);
        h.state_mut().conectando = true;
        h.run();
        clica(&mut h, "Conectar a PC");
        assert!(h.state().acoes.is_empty());
        h.state_mut().conectando = false;
        h.run();
        clica(&mut h, "Conectar a PC");
        assert_eq!(h.state().acoes, [Acao::Conectar(1)]);
    }

    #[test]
    fn aba_de_pasta_filtra_pelo_teclado() {
        let lista = vec![conexao(1, "PC", "Casa"), conexao(2, "Outro", "")];
        let mut h = abre(&["Casa"], lista);
        assert_eq!(h.get_all_by_label_contains("Conectar a").count(), 2);
        h.get_by_label("Casa (1)").focus();
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(h.state().conexoes.aba.as_deref(), Some("Casa"));
        h.get_by_label("Conectar a PC");
        assert!(h.query_by_label("Conectar a Outro").is_none());
    }
}
