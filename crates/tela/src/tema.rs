//! Identidade visual do silli para o egui: cores, letras, medidas e componentes num lugar só.
//! A referência é `silli-manual-claude-code.pdf` (na raiz); as cores são as de
//! `silli/interface/silli.css`. Tela nova usa o que está aqui; se faltar uma peça, ela entra aqui.
//!
//! No PC, as medidas são de mesa (mouse e teclado): controles de 36 px e letras de 14 px. O modo
//! escuro é o padrão; o claro é o do kit. A escolha fica em `%APPDATA%\Silli\tema.txt`.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Stroke, StrokeKind,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// Cores do kit.
pub const AMEIXA: Color32 = Color32::from_rgb(0x38, 0x0F, 0x32);
pub const CREME: Color32 = Color32::from_rgb(0xFF, 0xF9, 0xE8);
pub const MANTEIGA: Color32 = Color32::from_rgb(0xFF, 0xF1, 0x95);
pub const CORAL: Color32 = Color32::from_rgb(0xFF, 0x51, 0x59);
pub const CONECTADO: Color32 = Color32::from_rgb(0x21, 0x60, 0x48);
pub const ERRO: Color32 = Color32::from_rgb(0x98, 0x2B, 0x38);
const INDISPONIVEL: Color32 = Color32::from_rgb(0xE8, 0xDD, 0xD8);

/// Cores de uma tela. O texto e os estados têm contraste de leitura (4,5) sobre os fundos em que
/// aparecem, e o contorno de campos e botões tem pelo menos 3 (confere `testes`).
#[derive(Clone, Copy, Debug)]
pub struct Paleta {
    /// Atrás de tudo.
    pub fundo: Color32,
    /// Cartões, barras e janelas.
    pub superficie: Color32,
    /// Dentro dos campos.
    pub campo: Color32,
    pub texto: Color32,
    /// Rótulos, detalhes e dicas dentro dos campos.
    pub suave: Color32,
    /// Separa áreas (cartões, barras); não precisa de contraste.
    pub borda: Color32,
    /// Em volta do que se clica ou digita.
    pub contorno: Color32,
    /// Opção atual, item sob o mouse e avisos que pedem atenção.
    pub destaque: Color32,
    pub principal: Color32,
    pub principal_texto: Color32,
    relevo: Color32,
    indisponivel: Color32,
    indisponivel_texto: Color32,
    pub conectado: Color32,
    pub erro: Color32,
    foco: Color32,
    selecao: Color32,
    sombra: Color32,
    /// Atrás de um diálogo.
    veu: Color32,
}

/// O kit como ele é: creme, ameixa e manteiga.
pub const CLARA: Paleta = Paleta {
    fundo: Color32::from_rgb(0xF6, 0xEE, 0xDA),
    superficie: CREME,
    campo: CREME,
    texto: AMEIXA,
    suave: Color32::from_rgb(0x74, 0x55, 0x69),
    borda: Color32::from_rgb(0xE2, 0xD3, 0xC1),
    contorno: Color32::from_rgb(0x8C, 0x6A, 0x84),
    destaque: MANTEIGA,
    principal: AMEIXA,
    principal_texto: CREME,
    relevo: Color32::from_rgb(0x1A, 0x06, 0x17),
    indisponivel: INDISPONIVEL,
    indisponivel_texto: AMEIXA,
    conectado: CONECTADO,
    erro: ERRO,
    foco: AMEIXA,
    selecao: MANTEIGA,
    sombra: Color32::from_rgba_premultiplied(0x38, 0x0F, 0x32, 0x40),
    veu: Color32::from_rgba_premultiplied(0x12, 0x05, 0x10, 0x52),
};

/// Ameixa bem escura no fundo; manteiga no botão principal e no foco (o manual pede anel manteiga
/// em fundo escuro). Verde e vinho do kit não se leem no escuro: aqui são versões claras.
pub const ESCURA: Paleta = Paleta {
    fundo: Color32::from_rgb(0x1C, 0x09, 0x19),
    superficie: Color32::from_rgb(0x2A, 0x0E, 0x26),
    campo: Color32::from_rgb(0x1C, 0x09, 0x19),
    texto: CREME,
    suave: Color32::from_rgb(0xB5, 0x9A, 0xAE),
    borda: Color32::from_rgb(0x47, 0x21, 0x3F),
    contorno: Color32::from_rgb(0x8A, 0x5F, 0x82),
    destaque: Color32::from_rgb(0x4A, 0x1F, 0x43),
    principal: MANTEIGA,
    principal_texto: AMEIXA,
    relevo: Color32::from_rgb(0x9C, 0x8A, 0x3A),
    indisponivel: Color32::from_rgb(0x3B, 0x24, 0x37),
    indisponivel_texto: Color32::from_rgb(0xB5, 0x9A, 0xAE),
    conectado: Color32::from_rgb(0x6F, 0xD6, 0xA6),
    erro: CORAL,
    foco: MANTEIGA,
    selecao: Color32::from_rgb(0x6A, 0x35, 0x61),
    sombra: Color32::from_rgba_premultiplied(0, 0, 0, 0x90),
    veu: Color32::from_rgba_premultiplied(0, 0, 0, 0x8C),
};

/// Altura mínima de botões e campos.
pub const ALTURA: f32 = 36.0;
/// Abaixo desta largura, os controles ficam empilhados.
pub const ESTREITA: f32 = 640.0;
/// Largura máxima de um formulário ou menu.
pub const FORMULARIO: f32 = 480.0;
const RAIO: u8 = 8;
const RAIO_CARTAO: u8 = 12;
/// Relevo do botão principal e quanto ele desce ao ser pressionado.
const RELEVO: f32 = 2.0;
const FOCO: f32 = 2.0;
/// Respiro dentro de um cartão.
pub const RESPIRO: i8 = 16;

// ---------------------------------------------------------------- letras

fn negrito(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("negrito".into()))
}

fn extra(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("extra".into()))
}

/// Inicial do nome, no lugar da prévia.
pub fn letra_grande() -> FontId {
    extra(32.0)
}

/// Título de tela ou de seção: 20/26, peso 800.
pub fn titulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(extra(20.0))
        .line_height(Some(26.0))
        .color(cor().texto)
}

/// Número que se lê de longe (o código deste PC).
pub fn numero(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(extra(26.0))
        .line_height(Some(32.0))
        .color(cor().texto)
}

/// Título dentro de um cartão ou de uma janela.
pub fn subtitulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(negrito(14.0))
        .line_height(Some(20.0))
        .color(cor().texto)
}

/// Corpo: 14/20.
pub fn texto(s: impl Into<String>) -> RichText {
    RichText::new(s).size(14.0).line_height(Some(20.0))
}

/// Rótulos e detalhes: 12/16, na cor suave.
pub fn rotulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .size(12.0)
        .line_height(Some(16.0))
        .color(cor().suave)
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
static ESCURO: AtomicBool = AtomicBool::new(true);

/// Lê de novo a opção "Efeitos de animação" do Windows.
pub fn confere_movimento() {
    MOVIMENTO_REDUZIDO.store(!crate::win::animacoes_ligadas(), Ordering::Relaxed);
}

pub fn escuro() -> bool {
    ESCURO.load(Ordering::Relaxed)
}

/// As cores do modo atual.
pub fn cor() -> &'static Paleta {
    if escuro() {
        &ESCURA
    } else {
        &CLARA
    }
}

fn preferencia() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(base).join("Silli").join("tema.txt"))
}

/// Troca o modo e lembra da escolha (só deste usuário, neste PC).
pub fn define_escuro(ctx: &egui::Context, escuro: bool) {
    ESCURO.store(escuro, Ordering::Relaxed);
    aplica_cores(ctx);
    if let Some(arquivo) = preferencia() {
        let nome = if escuro { "escuro" } else { "claro" };
        if let Err(e) = crate::recentes::grava(&arquivo, nome.as_bytes()) {
            eprintln!("aviso: não consegui guardar o tema: {e}");
        }
    }
}

/// Aplica o tema a tudo, inclusive às peças do próprio egui.
pub fn aplica(ctx: &egui::Context) {
    confere_movimento();
    if let Some(arquivo) = preferencia() {
        if let Ok(s) = std::fs::read_to_string(arquivo) {
            ESCURO.store(s.trim() != "claro", Ordering::Relaxed);
        }
    }
    ctx.set_fonts(fontes());
    aplica_cores(ctx);
}

fn aplica_cores(ctx: &egui::Context) {
    let p = *cor();
    let escuro = escuro();
    ctx.set_theme(if escuro {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        s.text_styles = [
            (Small, FontId::proportional(12.0)),
            (Body, FontId::proportional(14.0)),
            (Monospace, FontId::monospace(14.0)),
            (Button, negrito(14.0)),
            (Heading, negrito(14.0)),
        ]
        .into();
        s.animation_time = if MOVIMENTO_REDUZIDO.load(Ordering::Relaxed) {
            0.0
        } else {
            0.12
        };

        let e = &mut s.spacing;
        e.item_spacing = egui::vec2(8.0, 8.0);
        e.button_padding = egui::vec2(14.0, 8.0);
        e.window_margin = Margin::same(RESPIRO);
        e.menu_margin = Margin::same(6);
        e.interact_size = egui::vec2(ALTURA, 20.0);
        e.icon_width = 18.0;
        e.icon_width_inner = 10.0;
        e.icon_spacing = 8.0;
        e.slider_rail_height = 6.0;

        let mut v = if escuro {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.dark_mode = escuro;
        v.override_text_color = None;
        v.weak_text_color = Some(p.suave);
        v.disabled_alpha = 1.0;
        v.panel_fill = p.fundo;
        v.window_fill = p.superficie;
        v.window_stroke = Stroke::new(1.0, p.borda);
        v.window_corner_radius = CornerRadius::same(RAIO_CARTAO);
        v.menu_corner_radius = CornerRadius::same(RAIO_CARTAO);
        v.window_shadow = sombra(&p);
        v.popup_shadow = sombra(&p);
        v.window_highlight_topmost = false;
        v.faint_bg_color = p.destaque;
        v.extreme_bg_color = p.campo;
        v.code_bg_color = p.campo;
        v.text_edit_bg_color = Some(p.campo);
        v.hyperlink_color = p.texto;
        v.warn_fg_color = p.erro;
        v.error_fg_color = p.erro;
        v.selection.bg_fill = p.selecao;
        v.selection.stroke = Stroke::new(1.0, p.texto);
        v.text_cursor.stroke = Stroke::new(2.0, p.texto);
        let w = &mut v.widgets;
        for w in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            w.corner_radius = CornerRadius::same(RAIO);
            w.bg_fill = p.campo;
            w.weak_bg_fill = p.campo;
            w.bg_stroke = Stroke::new(1.0, p.contorno);
            w.fg_stroke = Stroke::new(1.5, p.texto);
            w.expansion = 0.0;
        }
        // Linhas que separam áreas (painéis).
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.borda);
        w.noninteractive.bg_fill = p.superficie;
        w.noninteractive.fg_stroke.width = 1.0;
        for w in [&mut w.hovered, &mut w.active, &mut w.open] {
            w.bg_fill = p.destaque;
            w.weak_bg_fill = p.destaque;
        }
        s.visuals = v;
    });
}

fn sombra(p: &Paleta) -> egui::Shadow {
    egui::Shadow {
        offset: [3, 5],
        blur: 12,
        spread: 0,
        color: p.sombra,
    }
}

// ---------------------------------------------------------------- superfícies

/// Cartão comum: plano.
pub fn cartao() -> Frame {
    Frame::new()
        .fill(cor().superficie)
        .stroke(Stroke::new(1.0, cor().borda))
        .corner_radius(RAIO_CARTAO)
        .inner_margin(RESPIRO)
}

/// O que se abre acima da tela tem sombra.
pub fn painel() -> Frame {
    cartao().shadow(sombra(cor()))
}

/// Faixa de cima ou da lateral: superfície sem cantos.
pub fn faixa() -> Frame {
    Frame::new().fill(cor().superficie)
}

/// Diálogo que segura a atenção: véu escuro atrás.
pub fn dialogo(id: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .frame(painel())
        .backdrop_color(cor().veu)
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
        let (area, _) = ui.allocate_exact_size(egui::vec2(10.0, 20.0), egui::Sense::hover());
        ui.painter().circle_filled(area.center(), 4.0, cor);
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
    // Afastamento e traço de 2 px; pode passar um pouco da área de quem desenha.
    let fora = 2.0 * FOCO;
    ui.painter()
        .with_clip_rect(ui.clip_rect().expand(fora))
        .rect_stroke(
            area.expand(FOCO),
            CornerRadius::same(raio + FOCO as u8),
            Stroke::new(FOCO, cor().foco),
            StrokeKind::Outside,
        );
}

// ---------------------------------------------------------------- botões

#[derive(Clone, Copy, PartialEq)]
enum Tipo {
    Principal,
    Secundario,
    /// Linha de menu: sem contorno, texto à esquerda, fundo de destaque no mouse.
    Item,
    /// Dentro de um `grupo` da barra: sem contorno próprio (o grupo tem um só), fundo de
    /// destaque no mouse.
    Ferramenta,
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
    /// Abre um menu: desenha a seta para baixo depois do texto.
    seta: bool,
}

pub fn principal(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Principal, rotulo)
}

pub fn secundario(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Secundario, rotulo)
}

/// Botão de barra, para pôr dentro de um `grupo`.
pub fn ferramenta(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Ferramenta, rotulo)
}

impl Botao {
    fn novo(tipo: Tipo, rotulo: impl Into<String>) -> Self {
        Self {
            rotulo: rotulo.into(),
            descricao: None,
            tipo,
            largura: None,
            marcado: None,
            seta: false,
        }
    }

    /// Abre um menu (seta para baixo depois do texto).
    pub fn seta(mut self) -> Self {
        self.seta = true;
        self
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
        const LADO: f32 = 14.0;
        let p = cor();
        let ligado = ui.is_enabled();
        let principal = self.tipo == Tipo::Principal;
        let item = self.tipo == Tipo::Item;
        let ferramenta = self.tipo == Tipo::Ferramenta;
        // Seta de menu: 8 px de desenho + 6 px de folga depois do texto.
        let seta = if self.seta { 14.0 } else { 0.0 };
        let (fundo, letra) = match (ligado, self.tipo, self.marcado) {
            (false, ..) => (p.indisponivel, p.indisponivel_texto),
            (true, Tipo::Principal, _) => (p.principal, p.principal_texto),
            (true, _, Some(true)) => (p.destaque, p.texto),
            (true, Tipo::Item | Tipo::Ferramenta, _) => (Color32::TRANSPARENT, p.texto),
            (true, Tipo::Secundario, _) => (p.superficie, p.texto),
        };
        // Rótulo longo quebra a linha em vez de sair da tela.
        let sinal = self.rotulo.chars().count() == 1;
        let lado = if sinal { 6.0 } else { LADO };
        let largura_max = self.largura.unwrap_or(ui.available_width()).max(ALTURA);
        let mut trabalho = egui::text::LayoutJob::simple(
            self.rotulo.clone(),
            negrito(14.0),
            letra,
            (largura_max - 2.0 * lado - seta).max(1.0),
        );
        for s in &mut trabalho.sections {
            s.format.line_height = Some(20.0);
        }
        let letras = ui.fonts_mut(|f| f.layout_job(trabalho));
        let largura = self
            .largura
            .unwrap_or((letras.size().x + 2.0 * lado + seta).max(ALTURA));
        // Dentro do grupo: a moldura (2 px de folga + 1 px de contorno em cima e embaixo) completa
        // a altura dos outros botões.
        let altura = if ferramenta {
            (letras.size().y + 10.0).max(ALTURA - 6.0)
        } else {
            (letras.size().y + 16.0).max(ALTURA)
        };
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
        let raio = CornerRadius::same(if ferramenta { RAIO - 2 } else { RAIO });
        if principal && ligado && !(reduzido && pressionado) {
            let sombra = egui::Rect::from_min_size(
                area.min + egui::vec2(0.0, RELEVO),
                egui::vec2(largura, altura),
            );
            ui.painter().rect_filled(sombra, raio, p.relevo);
        }
        let fundo = if (item || ferramenta) && ligado && r.hovered() {
            p.destaque
        } else {
            fundo
        };
        ui.painter().rect_filled(face, raio, fundo);
        if self.tipo == Tipo::Secundario && ligado {
            ui.painter()
                .rect_stroke(face, raio, Stroke::new(1.0, p.contorno), StrokeKind::Inside);
        }
        let onde = if item {
            egui::pos2(face.left() + lado, face.center().y - letras.size().y / 2.0)
        } else {
            face.center() - letras.size() / 2.0 - egui::vec2(seta / 2.0, 0.0)
        };
        if self.seta {
            // "v" de 8 × 4 px logo depois do texto.
            let x = onde.x + letras.size().x + 6.0;
            let y = face.center().y - 1.0;
            let traco = Stroke::new(1.5, letra);
            let pontos = [
                egui::pos2(x, y - 2.0),
                egui::pos2(x + 4.0, y + 2.0),
                egui::pos2(x + 8.0, y - 2.0),
            ];
            ui.painter().line_segment([pontos[0], pontos[1]], traco);
            ui.painter().line_segment([pontos[1], pontos[2]], traco);
        }
        if ligado && r.hovered() && !item && !ferramenta {
            for linha in &letras.rows {
                let l = linha.rect().translate(onde.to_vec2());
                ui.painter()
                    .hline(l.x_range(), l.bottom() - 1.0, Stroke::new(1.5, letra));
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

/// Botões de barra lado a lado numa moldura só, com uma divisória fina entre eles. Use
/// `ferramenta(...)` dentro e `divisoria` entre um e outro.
pub fn grupo<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = cor();
    Frame::new()
        .stroke(Stroke::new(1.0, p.contorno))
        .corner_radius(CornerRadius::same(RAIO))
        .inner_margin(2)
        .show(ui, |ui| {
            // Herda a linha de quem chama (inclusive da direita para a esquerda); um
            // `horizontal` aqui reservaria 36 px de altura dentro de 32 e desceria o grupo.
            ui.spacing_mut().item_spacing.x = 2.0;
            f(ui)
        })
        .inner
}

/// Traço vertical entre dois botões de um `grupo`.
pub fn divisoria(ui: &mut egui::Ui) {
    let (area, _) = ui.allocate_exact_size(egui::vec2(1.0, ALTURA - 18.0), egui::Sense::hover());
    ui.painter()
        .vline(area.center().x, area.y_range(), Stroke::new(1.0, cor().borda));
}

/// Botão que abre um menu. O menu aparece acima da tela, com sombra.
pub fn menu(
    ui: &mut egui::Ui,
    botao: Botao,
    conteudo: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    menu_aberto(ui, botao, false, conteudo)
}

/// `menu` que já se abre quando `abrir` é true (ex.: as fotos de teste).
pub fn menu_aberto(
    ui: &mut egui::Ui,
    botao: Botao,
    abrir: bool,
    conteudo: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let r = ui.add(botao);
    // Fecha com Esc, ao clicar fora ou quando o item escolhido chama `ui.close()`.
    let fecha = egui::PopupCloseBehavior::CloseOnClickOutside;
    let mut menu = egui::Popup::menu(&r).close_behavior(fecha).gap(6.0);
    if abrir {
        menu = menu.open_memory(egui::SetOpenCommand::Bool(true));
    }
    menu.show(|ui| {
        ui.set_max_width(FORMULARIO.min(ui.ctx().content_rect().width() - 48.0));
        // O egui justifica o texto dos menus; aqui ele fica alinhado à esquerda.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            conteudo(ui)
        });
    });
    r
}

/// Linha de menu. `marcado` = é a opção atual.
pub fn item(ui: &mut egui::Ui, marcado: bool, s: impl Into<String>) -> egui::Response {
    let largura = ui.available_width().clamp(200.0, FORMULARIO);
    ui.add(Botao::novo(Tipo::Item, s).marcado(marcado).largura(largura))
}

/// Linha de menu que só faz uma coisa (sem "opção atual").
pub fn acao(ui: &egui::Ui, s: impl Into<String>) -> Botao {
    let largura = ui.available_width().clamp(200.0, FORMULARIO);
    Botao::novo(Tipo::Item, s).largura(largura)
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
        ui.spacing_mut().item_spacing.y = 4.0;
        let etiqueta = ui.label(rotulo(nome));
        let r = campo_sem_rotulo(ui, editor, erro.is_some()).labelled_by(etiqueta.id);
        if let Some(erro) = erro {
            ui.add(egui::Label::new(rotulo(erro).color(cor().erro)).wrap());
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
    let p = cor();
    let ligado = ui.is_enabled();
    let moldura = Frame::new()
        .fill(if ligado { p.campo } else { p.indisponivel })
        .stroke(Stroke::new(1.0, if erro { p.erro } else { p.contorno }))
        .corner_radius(RAIO)
        // Com a borda: 12 px de cada lado e 36 px de altura.
        .inner_margin(Margin::symmetric(11, 7));
    let r = ui.add(
        editor
            .font(FontId::proportional(14.0))
            .text_color(if ligado { p.texto } else { p.indisponivel_texto })
            .frame(moldura)
            .min_size(egui::vec2(0.0, ALTURA))
            .align(egui::Align2::LEFT_CENTER),
    );
    if r.has_focus() {
        anel_de_foco(ui, r.rect, RAIO);
    }
    r
}

/// Caixa de marcar.
pub fn marcador(ui: &mut egui::Ui, ligado: &mut bool, s: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        let caixa = &mut ui.visuals_mut().widgets;
        for w in [&mut caixa.inactive, &mut caixa.hovered, &mut caixa.active] {
            w.corner_radius = CornerRadius::same(4);
        }
        caixa.noninteractive.corner_radius = CornerRadius::same(4);
        caixa.noninteractive.bg_fill = cor().indisponivel;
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
    /// Para fundo claro e para fundo escuro.
    logo: [egui::TextureHandle; 2],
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
        let clara = include_bytes!("../../../silli/marca/logo-clara.png");
        let escura = include_bytes!("../../../silli/marca/logo-escura.png");
        let icone = include_bytes!("../../../silli/icones/silli-256.png");
        Self {
            logo: [
                textura(ctx, "logo-clara", clara),
                textura(ctx, "logo-escura", escura),
            ],
            icone: textura(ctx, "icone", icone),
        }
    }

    /// Assinatura na altura pedida, na versão do fundo atual.
    pub fn logo(&self, ui: &mut egui::Ui, altura: f32) -> egui::Response {
        let logo = &self.logo[usize::from(escuro())];
        let t = logo.size_vec2();
        ui.add(
            egui::Image::new(logo)
                .fit_to_exact_size(egui::vec2(altura * t.x / t.y, altura))
                .alt_text("silli"),
        )
    }

    pub fn icone(&self, ui: &mut egui::Ui, lado: f32) {
        ui.add(
            egui::Image::new(&self.icone)
                .fit_to_exact_size(egui::vec2(lado, lado))
                .corner_radius(6)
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
            ("coral", CORAL),
            ("conectado", CONECTADO),
            ("erro", ERRO),
        ] {
            let [r, g, b, _] = cor.to_array();
            let linha = format!("--silli-{nome}: #{r:02X}{g:02X}{b:02X};");
            assert!(css.contains(&linha), "{linha}");
        }
        // O modo claro é o do kit.
        assert_eq!(CLARA.texto, AMEIXA);
        assert_eq!(CLARA.superficie, CREME);
        assert_eq!(CLARA.conectado, CONECTADO);
        assert_eq!(CLARA.erro, ERRO);
        assert_eq!(ESCURA.principal, MANTEIGA);
        assert_eq!(ESCURA.foco, MANTEIGA, "o manual pede anel manteiga no escuro");
    }

    fn contraste(a: Color32, b: Color32) -> f32 {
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
        let (a, b) = (luz(a), luz(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn textos_tem_contraste_de_leitura_nos_dois_modos() {
        for (modo, p) in [("claro", CLARA), ("escuro", ESCURA)] {
            let mut pares = vec![
                ("principal", p.principal_texto, p.principal),
                ("indisponível", p.indisponivel_texto, p.indisponivel),
                ("texto no destaque", p.texto, p.destaque),
            ];
            for (nome, fundo) in [
                ("fundo", p.fundo),
                ("superfície", p.superficie),
                ("campo", p.campo),
            ] {
                pares.push((nome, p.texto, fundo));
                pares.push((nome, p.suave, fundo));
                pares.push((nome, p.conectado, fundo));
                pares.push((nome, p.erro, fundo));
            }
            for (onde, letra, fundo) in pares {
                let c = contraste(letra, fundo);
                assert!(c >= 4.5, "{modo}, {onde}: {letra:?} sobre {fundo:?}: {c}");
            }
            // Contorno de campos e botões, e o anel de foco: 3 (WCAG 1.4.11).
            for (nome, cor) in [("contorno", p.contorno), ("foco", p.foco)] {
                for fundo in [p.fundo, p.superficie, p.campo] {
                    let c = contraste(cor, fundo);
                    assert!(c >= 3.0, "{modo}, {nome}: {cor:?} sobre {fundo:?}: {c}");
                }
            }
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
    fn botao_tem_as_medidas_de_mesa_e_quebra_rotulo_longo() {
        let longo = "Encerrar a sessão com o computador de nome muito comprido do escritório";
        let h = tela(360.0, |ui| {
            ui.add(principal("Conectar"));
            ui.add(secundario("Ok"));
            ui.add(secundario("×").descricao("Esquecer"));
            ui.add(principal(longo));
        });
        let area = |nome: &str| h.get_by_label(nome).rect();
        assert_eq!(area("Conectar").height(), ALTURA + RELEVO);
        assert!(area("Conectar").width() > 28.0 + 50.0);
        assert_eq!(area("Ok").height(), ALTURA);
        assert_eq!(area("Esquecer").size(), egui::vec2(ALTURA, ALTURA));
        assert!(area(longo).right() <= 360.0 && area(longo).height() > ALTURA + 16.0);
    }

    #[test]
    fn campo_tem_a_altura_do_botao_e_mostra_como_corrigir() {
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
        assert_eq!(campo.top() - nome.bottom(), 4.0);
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
