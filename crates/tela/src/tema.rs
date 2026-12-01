//! Identidade visual do silli para o egui: cores, letras, medidas e componentes num lugar só.
//! A referência é `silli-manual-claude-code.pdf` (na raiz); as cores são as de
//! `silli/interface/silli.css`. Tela nova usa o que está aqui; se faltar uma peça, ela entra aqui.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Stroke, StrokeKind,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const AMEIXA: Color32 = Color32::from_rgb(0x38, 0x0F, 0x32);
pub const CREME: Color32 = Color32::from_rgb(0xFF, 0xF9, 0xE8);
pub const MANTEIGA: Color32 = Color32::from_rgb(0xFF, 0xF1, 0x95);
pub const CONECTADO: Color32 = Color32::from_rgb(0x21, 0x60, 0x48);
pub const ERRO: Color32 = Color32::from_rgb(0x98, 0x2B, 0x38);
/// Dica dentro do campo: mais clara que o texto digitado, ainda legível (contraste acima de 4,5).
const DICA: Color32 = Color32::from_rgb(0x74, 0x55, 0x69);
const INDISPONIVEL: Color32 = Color32::from_rgb(0xE8, 0xDD, 0xD8);

/// Altura mínima de botões, campos e itens de menu.
pub const ALTURA: f32 = 48.0;
/// Abaixo desta largura, os controles ficam empilhados.
pub const ESTREITA: f32 = 640.0;
/// Largura máxima de um formulário.
pub const FORMULARIO: f32 = 480.0;
const RAIO: u8 = 12;
const RAIO_CARTAO: u8 = 16;
const BORDA: Stroke = Stroke {
    width: 2.0,
    color: AMEIXA,
};
/// Relevo do botão principal e quanto ele desce ao ser pressionado.
const RELEVO: f32 = 3.0;
const FOCO: f32 = 3.0;
const SOMBRA_PAINEL: egui::Shadow = egui::Shadow {
    offset: [4, 6],
    blur: 0,
    spread: 0,
    color: AMEIXA,
};

// ---------------------------------------------------------------- letras

fn negrito(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("negrito".into()))
}

fn extra(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("extra".into()))
}

/// Inicial do nome, no lugar da prévia.
pub fn letra_grande() -> FontId {
    extra(48.0)
}

/// Título de tela: 28/34, peso 800.
pub fn titulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(extra(28.0))
        .line_height(Some(34.0))
        .color(AMEIXA)
}

/// Título dentro de um cartão ou de uma janela.
pub fn subtitulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(negrito(16.0))
        .line_height(Some(24.0))
        .color(AMEIXA)
}

/// Corpo: 16/24.
pub fn texto(s: impl Into<String>) -> RichText {
    RichText::new(s).size(16.0).line_height(Some(24.0))
}

/// Rótulos e detalhes: 14/20.
pub fn rotulo(s: impl Into<String>) -> RichText {
    RichText::new(s).size(14.0).line_height(Some(20.0))
}

fn fontes() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    // As letras padrão do egui continuam atrás da Open Sans, para símbolos que ela não tem.
    let reserva = f.families[&FontFamily::Proportional].clone();
    let familias = [
        (
            "open-sans",
            &include_bytes!("../../../silli/fontes/open_sans_regular.ttf")[..],
            vec![FontFamily::Proportional, FontFamily::Monospace],
        ),
        (
            "open-sans-700",
            &include_bytes!("../../../silli/fontes/open_sans_bold.ttf")[..],
            vec![FontFamily::Name("negrito".into())],
        ),
        (
            "open-sans-800",
            &include_bytes!("../../../silli/fontes/open_sans_extrabold.ttf")[..],
            vec![FontFamily::Name("extra".into())],
        ),
    ];
    for (nome, bytes, usos) in familias {
        let dados = egui::FontData::from_static(bytes);
        f.font_data.insert(nome.into(), Arc::new(dados));
        for uso in usos {
            let mut lista = vec![nome.to_string()];
            lista.extend(reserva.iter().cloned());
            f.families.insert(uso, lista);
        }
    }
    f
}

// ---------------------------------------------------------------- tema

/// Com as animações do Windows desligadas, o botão não se move.
static MOVIMENTO_REDUZIDO: AtomicBool = AtomicBool::new(false);

/// Lê de novo a opção "Efeitos de animação" do Windows.
pub fn confere_movimento() {
    MOVIMENTO_REDUZIDO.store(!crate::win::animacoes_ligadas(), Ordering::Relaxed);
}

/// Aplica o tema a tudo, inclusive às peças do próprio egui.
pub fn aplica(ctx: &egui::Context) {
    confere_movimento();
    ctx.set_fonts(fontes());
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        s.text_styles = [
            (Small, FontId::proportional(14.0)),
            (Body, FontId::proportional(16.0)),
            (Monospace, FontId::monospace(16.0)),
            (Button, negrito(16.0)),
            (Heading, negrito(16.0)),
        ]
        .into();
        s.animation_time = if MOVIMENTO_REDUZIDO.load(Ordering::Relaxed) {
            0.0
        } else {
            0.12
        };

        let e = &mut s.spacing;
        e.item_spacing = egui::vec2(8.0, 8.0);
        e.button_padding = egui::vec2(20.0, 10.0);
        e.window_margin = Margin::same(24);
        e.menu_margin = Margin::same(8);
        e.interact_size = egui::vec2(ALTURA, 24.0);
        e.icon_width = 24.0;
        e.icon_width_inner = 14.0;
        e.icon_spacing = 8.0;
        e.slider_rail_height = 8.0;

        let mut v = egui::Visuals::light();
        v.override_text_color = None;
        v.weak_text_color = Some(DICA);
        v.disabled_alpha = 1.0;
        v.panel_fill = CREME;
        v.window_fill = CREME;
        v.window_stroke = BORDA;
        v.window_corner_radius = CornerRadius::same(RAIO_CARTAO);
        v.menu_corner_radius = CornerRadius::same(RAIO_CARTAO);
        v.window_shadow = SOMBRA_PAINEL;
        v.popup_shadow = SOMBRA_PAINEL;
        v.window_highlight_topmost = false;
        v.faint_bg_color = MANTEIGA;
        v.extreme_bg_color = CREME;
        v.code_bg_color = CREME;
        v.text_edit_bg_color = Some(CREME);
        v.hyperlink_color = AMEIXA;
        v.warn_fg_color = ERRO;
        v.error_fg_color = ERRO;
        v.selection.bg_fill = MANTEIGA;
        v.selection.stroke = Stroke::new(1.0, AMEIXA);
        let w = &mut v.widgets;
        for w in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            w.corner_radius = CornerRadius::same(RAIO);
            w.bg_fill = CREME;
            w.weak_bg_fill = CREME;
            w.bg_stroke = BORDA;
            w.fg_stroke = BORDA;
            w.expansion = 0.0;
        }
        w.noninteractive.fg_stroke.width = 1.0;
        for w in [&mut w.hovered, &mut w.active, &mut w.open] {
            w.bg_fill = MANTEIGA;
            w.weak_bg_fill = MANTEIGA;
        }
        s.visuals = v;
    });
}

// ---------------------------------------------------------------- superfícies

/// Cartão comum: plano.
pub fn cartao() -> Frame {
    Frame::new()
        .fill(CREME)
        .stroke(BORDA)
        .corner_radius(RAIO_CARTAO)
        .inner_margin(24)
}

/// O que se abre acima da tela tem a sombra sólida.
pub fn painel() -> Frame {
    cartao().shadow(SOMBRA_PAINEL)
}

/// Diálogo que segura a atenção: fundo ameixa a 32% atrás.
pub fn dialogo(id: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .frame(painel())
        .backdrop_color(AMEIXA.gamma_multiply(0.32))
}

/// Linha com tudo centralizado na altura de um botão principal.
pub fn linha<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let tamanho = egui::vec2(ui.available_width(), ALTURA + RELEVO);
    let meio = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(tamanho, meio, |ui| {
        ui.set_min_height(tamanho.y);
        f(ui)
    })
    .inner
}

/// Ponto colorido + texto: a cor nunca informa sozinha.
pub fn estado(ui: &mut egui::Ui, cor: Color32, s: impl Into<String>) -> egui::Response {
    ui.horizontal_top(|ui| {
        let (area, _) = ui.allocate_exact_size(egui::vec2(12.0, 24.0), egui::Sense::hover());
        ui.painter().circle_filled(area.center(), 5.0, cor);
        ui.add(egui::Label::new(texto(s).color(cor)).wrap())
    })
    .inner
}

/// Mesmo anel nas peças do próprio egui (ex.: controle de volume).
pub fn mostra_foco(ui: &egui::Ui, r: &egui::Response) {
    if r.has_focus() {
        anel_de_foco(ui, r.rect, RAIO);
    }
}

fn anel_de_foco(ui: &egui::Ui, area: egui::Rect, raio: u8) {
    let cor = if ui.visuals().dark_mode {
        MANTEIGA
    } else {
        AMEIXA
    };
    // 3 px de afastamento e 3 px de traço; pode passar um pouco da área de quem desenha.
    let fora = 2.0 * FOCO;
    ui.painter()
        .with_clip_rect(ui.clip_rect().expand(fora))
        .rect_stroke(
            area.expand(FOCO),
            CornerRadius::same(raio + FOCO as u8),
            Stroke::new(FOCO, cor),
            StrokeKind::Outside,
        );
}

// ---------------------------------------------------------------- botões

#[derive(Clone, Copy, PartialEq)]
enum Tipo {
    Principal,
    Secundario,
}

/// Botão do manual. Desabilitar com `ui.add_enabled(false, …)`.
#[must_use = "use ui.add(botao)"]
pub struct Botao {
    rotulo: String,
    /// O que o leitor de tela fala, quando o texto visível é só um sinal.
    descricao: Option<String>,
    tipo: Tipo,
    largura: Option<f32>,
    marcado: Option<bool>,
}

pub fn principal(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Principal, rotulo)
}

pub fn secundario(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Secundario, rotulo)
}

impl Botao {
    fn novo(tipo: Tipo, rotulo: impl Into<String>) -> Self {
        Self {
            rotulo: rotulo.into(),
            descricao: None,
            tipo,
            largura: None,
            marcado: None,
        }
    }

    pub fn largura(mut self, largura: f32) -> Self {
        self.largura = Some(largura);
        self
    }

    pub fn descricao(mut self, descricao: impl Into<String>) -> Self {
        self.descricao = Some(descricao.into());
        self
    }

    /// Liga/desliga (ex.: Chat aberto).
    pub fn marcado(mut self, marcado: bool) -> Self {
        self.marcado = Some(marcado);
        self
    }
}

impl egui::Widget for Botao {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        const LADO: f32 = 20.0;
        let ligado = ui.is_enabled();
        let principal = self.tipo == Tipo::Principal;
        let (fundo, letra) = match (ligado, principal, self.marcado) {
            (false, ..) => (INDISPONIVEL, AMEIXA),
            (true, true, _) => (AMEIXA, CREME),
            (true, false, Some(true)) => (MANTEIGA, AMEIXA),
            (true, false, _) => (CREME, AMEIXA),
        };
        // Rótulo longo quebra a linha em vez de sair da tela.
        let sinal = self.rotulo.chars().count() == 1;
        let lado = if sinal { 8.0 } else { LADO };
        let largura_max = self.largura.unwrap_or(ui.available_width()).max(ALTURA);
        let mut trabalho = egui::text::LayoutJob::simple(
            self.rotulo.clone(),
            negrito(16.0),
            letra,
            (largura_max - 2.0 * lado).max(1.0),
        );
        for s in &mut trabalho.sections {
            s.format.line_height = Some(24.0);
        }
        let letras = ui.fonts_mut(|f| f.layout_job(trabalho));
        let largura = self
            .largura
            .unwrap_or((letras.size().x + 2.0 * lado).max(ALTURA));
        let altura = (letras.size().y + 16.0).max(ALTURA);
        // O espaço do relevo é reservado sempre, para nada pular de lugar.
        let relevo = if principal { RELEVO } else { 0.0 };
        let (area, r) =
            ui.allocate_exact_size(egui::vec2(largura, altura + relevo), egui::Sense::click());
        r.widget_info(|| {
            let nome = self.descricao.as_deref().unwrap_or(&self.rotulo);
            match self.marcado {
                Some(m) => egui::WidgetInfo::selected(egui::Role::Button, ligado, m, nome),
                None => egui::WidgetInfo::labeled(egui::Role::Button, ligado, nome),
            }
        });
        if !ui.is_rect_visible(area) {
            return r;
        }

        let pressionado = ligado && r.is_pointer_button_down_on();
        let reduzido = MOVIMENTO_REDUZIDO.load(Ordering::Relaxed);
        let descida = if !principal || !ligado || reduzido {
            0.0
        } else {
            let desce = ui.ctx().animate_bool_with_time(r.id, pressionado, 0.12);
            desce * RELEVO
        };
        let face = egui::Rect::from_min_size(
            area.min + egui::vec2(0.0, descida),
            egui::vec2(largura, altura),
        );
        let raio = CornerRadius::same(RAIO);
        if principal && ligado && !(reduzido && pressionado) {
            let sombra = egui::Rect::from_min_size(
                area.min + egui::vec2(0.0, RELEVO),
                egui::vec2(largura, altura),
            );
            ui.painter().rect_filled(sombra, raio, AMEIXA);
        }
        ui.painter().rect_filled(face, raio, fundo);
        if !principal && ligado {
            ui.painter()
                .rect_stroke(face, raio, BORDA, StrokeKind::Inside);
        }
        let onde = face.center() - letras.size() / 2.0;
        if ligado && r.hovered() {
            for linha in &letras.rows {
                let l = linha.rect().translate(onde.to_vec2());
                ui.painter()
                    .hline(l.x_range(), l.bottom() - 2.0, Stroke::new(2.0, letra));
            }
        }
        ui.painter().galley(onde, letras, letra);
        if r.has_focus() {
            // Em volta do botão inteiro, com o relevo.
            anel_de_foco(ui, area, RAIO);
        }
        r
    }
}

/// Botão que abre um menu. O menu aparece acima da tela, com a sombra de painel.
pub fn menu(
    ui: &mut egui::Ui,
    botao: Botao,
    conteudo: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let r = ui.add(botao);
    // Fecha com Esc, ao clicar fora ou quando o item escolhido chama `ui.close()`.
    let fecha = egui::PopupCloseBehavior::CloseOnClickOutside;
    let menu = egui::Popup::menu(&r).close_behavior(fecha).gap(8.0);
    menu.show(|ui| {
        ui.set_max_width(FORMULARIO.min(ui.ctx().content_rect().width() - 48.0));
        // O egui justifica o texto dos menus; aqui ele fica alinhado à esquerda.
        ui.vertical(conteudo);
    });
    r
}

/// Linha de menu. `marcado` = é a opção atual.
pub fn item(ui: &mut egui::Ui, marcado: bool, s: impl Into<String>) -> egui::Response {
    let largura = ui.available_width().min(FORMULARIO);
    ui.add(secundario(s).marcado(marcado).largura(largura))
}

// ---------------------------------------------------------------- campos

/// Rótulo sempre visível acima do campo e, se houver erro, o que fazer para corrigir abaixo.
pub fn campo(
    ui: &mut egui::Ui,
    nome: &str,
    editor: egui::TextEdit<'_>,
    erro: Option<&str>,
) -> egui::Response {
    ui.vertical(|ui| {
        let etiqueta = ui.label(rotulo(nome));
        let r = campo_sem_rotulo(ui, editor, erro.is_some()).labelled_by(etiqueta.id);
        if let Some(erro) = erro {
            ui.add(egui::Label::new(rotulo(erro).color(ERRO)).wrap());
        }
        r
    })
    .inner
}

/// Só para edição rápida no lugar do próprio nome (ex.: renomear um cartão).
pub fn campo_sem_rotulo(
    ui: &mut egui::Ui,
    editor: egui::TextEdit<'_>,
    erro: bool,
) -> egui::Response {
    let ligado = ui.is_enabled();
    let moldura = Frame::new()
        .fill(if ligado { CREME } else { INDISPONIVEL })
        .stroke(Stroke::new(2.0, if erro { ERRO } else { AMEIXA }))
        .corner_radius(RAIO)
        // Com a borda: 16 px de cada lado e 48 px de altura.
        .inner_margin(Margin::symmetric(14, 10));
    let r = ui.add(
        editor
            .font(FontId::proportional(16.0))
            .text_color(AMEIXA)
            .frame(moldura)
            .min_size(egui::vec2(0.0, ALTURA))
            .align(egui::Align2::LEFT_CENTER),
    );
    if r.has_focus() {
        anel_de_foco(ui, r.rect, RAIO);
    }
    r
}

/// Caixa de marcar com área de toque de 48 px.
pub fn marcador(ui: &mut egui::Ui, ligado: &mut bool, s: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = ALTURA;
        let caixa = &mut ui.visuals_mut().widgets;
        for w in [&mut caixa.inactive, &mut caixa.hovered, &mut caixa.active] {
            w.corner_radius = CornerRadius::same(6);
        }
        caixa.noninteractive.corner_radius = CornerRadius::same(6);
        caixa.noninteractive.bg_fill = INDISPONIVEL;
        let r = ui.checkbox(ligado, texto(s));
        if r.has_focus() {
            anel_de_foco(ui, r.rect, RAIO);
        }
        r
    })
    .inner
}

// ---------------------------------------------------------------- marca

/// Desenhos da marca. A assinatura não aparece com menos de 100 px: nesse caso é o ícone.
pub struct Marca {
    logo: egui::TextureHandle,
    icone: egui::TextureHandle,
}

fn textura(ctx: &egui::Context, nome: &str, png: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("imagem do kit")
        .to_rgba8();
    let tamanho = [img.width() as usize, img.height() as usize];
    let cor = egui::ColorImage::from_rgba_unmultiplied(tamanho, img.as_raw());
    let opcoes = egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    };
    ctx.load_texture(nome, cor, opcoes)
}

impl Marca {
    pub fn carrega(ctx: &egui::Context) -> Self {
        let logo = include_bytes!("../../../silli/marca/logo-clara.png");
        let icone = include_bytes!("../../../silli/icones/silli-256.png");
        Self {
            logo: textura(ctx, "logo", logo),
            icone: textura(ctx, "icone", icone),
        }
    }

    /// Faixa de abertura, com a assinatura e a versão.
    pub fn cabecalho(&self, ui: &mut egui::Ui, versao: &str) {
        Frame::new()
            .fill(MANTEIGA)
            .corner_radius(RAIO_CARTAO)
            // Uma largura de olho (10% da assinatura) livre em volta da marca.
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let t = self.logo.size_vec2();
                    let largura = 160.0;
                    let r = ui.add(
                        egui::Image::new(&self.logo)
                            .fit_to_exact_size(egui::vec2(largura, largura * t.y / t.x))
                            .alt_text("silli"),
                    );
                    let direita = egui::Layout::right_to_left(egui::Align::Center);
                    let espaco = egui::vec2(ui.available_width(), r.rect.height());
                    ui.allocate_ui_with_layout(espaco, direita, |ui| {
                        ui.add(egui::Label::new(rotulo(versao)).wrap());
                    });
                });
            });
    }

    pub fn icone(&self, ui: &mut egui::Ui, lado: f32) {
        ui.add(
            egui::Image::new(&self.icone)
                .fit_to_exact_size(egui::vec2(lado, lado))
                .corner_radius(8)
                .alt_text("silli"),
        );
    }
}

/// Ícone da janela e da barra de tarefas.
pub fn icone_da_janela() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../silli/icones/silli-256.png"))
        .expect("ícone do kit")
}

#[cfg(test)]
mod testes {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    #[test]
    fn cores_sao_as_do_kit() {
        let css = include_str!("../../../silli/interface/silli.css");
        for (nome, cor) in [
            ("ameixa", AMEIXA),
            ("creme", CREME),
            ("manteiga", MANTEIGA),
            ("conectado", CONECTADO),
            ("erro", ERRO),
        ] {
            let [r, g, b, _] = cor.to_array();
            let linha = format!("--silli-{nome}: #{r:02X}{g:02X}{b:02X};");
            assert!(css.contains(&linha), "{linha}");
        }
    }

    #[test]
    fn textos_tem_contraste_de_leitura() {
        let luz = |c: Color32| {
            let [r, g, b, _] = c.to_array().map(|v| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let contraste = |a, b| {
            let (a, b) = (luz(a), luz(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for (letra, fundo) in [
            (AMEIXA, CREME),
            (AMEIXA, MANTEIGA),
            (AMEIXA, INDISPONIVEL),
            (DICA, CREME),
            (DICA, INDISPONIVEL),
            (CONECTADO, CREME),
            (CONECTADO, MANTEIGA),
            (ERRO, CREME),
        ] {
            let c = contraste(letra, fundo);
            assert!(c >= 4.5, "{letra:?} sobre {fundo:?}: {c}");
        }
    }

    fn tela<'a>(largura: f32, mut f: impl FnMut(&mut egui::Ui) + 'a) -> Harness<'a> {
        // As letras só valem no quadro seguinte ao de `aplica`.
        let mut pronta = false;
        let mut h = Harness::builder()
            .with_size(egui::vec2(largura, 600.0))
            .build_ui(move |ui| {
                if std::mem::replace(&mut pronta, true) {
                    f(ui);
                } else {
                    aplica(ui.ctx());
                }
            });
        h.run();
        h.run();
        h
    }

    #[test]
    fn botao_tem_as_medidas_do_manual_e_quebra_rotulo_longo() {
        let longo = "Encerrar a sessão com o computador de nome muito comprido do escritório";
        let h = tela(360.0, |ui| {
            ui.add(principal("Conectar"));
            ui.add(secundario("Ok"));
            ui.add(secundario("×").descricao("Esquecer"));
            ui.add(principal(longo));
        });
        let area = |nome: &str| h.get_by_label(nome).rect();
        assert_eq!(area("Conectar").height(), ALTURA + RELEVO);
        assert!(area("Conectar").width() > 40.0 + 60.0);
        assert_eq!(area("Ok").height(), ALTURA);
        assert_eq!(area("Esquecer").size(), egui::vec2(ALTURA, ALTURA));
        assert!(area(longo).right() <= 360.0 && area(longo).height() > 90.0);
    }

    #[test]
    fn campo_tem_48_de_altura_e_mostra_como_corrigir() {
        let mut texto = String::new();
        let h = tela(360.0, |ui| {
            let editor = egui::TextEdit::singleline(&mut texto).desired_width(f32::INFINITY);
            campo(ui, "Código", editor, Some("Digite os 9 números."));
        });
        let campo = h.get_by_role(egui::accesskit::Role::TextInput).rect();
        assert_eq!(campo.height(), ALTURA);
        assert!(campo.right() <= 360.0);
        let rotulo = egui::accesskit::Role::Label;
        let nome = h.get_by_role_and_label(rotulo, "Código").rect();
        assert_eq!(campo.top() - nome.bottom(), 8.0);
        assert!(h.get_by_label("Digite os 9 números.").rect().top() >= campo.bottom());
    }

    #[test]
    fn tab_passa_pelos_botoes_e_pula_o_desabilitado() {
        let mut ultimo = 0;
        {
            let mut h = tela(360.0, |ui| {
                if ui.add(principal("Um")).clicked() {
                    ultimo = 1;
                }
                if ui.add_enabled(false, principal("Dois")).clicked() {
                    ultimo = 2;
                }
                if ui.add(secundario("Três")).clicked() {
                    ultimo = 3;
                }
            });
            h.key_press(egui::Key::Tab);
            h.run();
            assert!(h.get_by_label("Um").is_focused());
            h.key_press(egui::Key::Tab);
            h.run();
            assert!(h.get_by_label("Três").is_focused());
            h.key_press(egui::Key::Enter);
            h.run();
            h.get_by_label("Dois").click();
            h.run();
        }
        assert_eq!(ultimo, 3);
    }
}
