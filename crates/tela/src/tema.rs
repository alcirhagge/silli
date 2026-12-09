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

/// Ícones de interface (Lucide, licença ISC): letras da fonte `silli/fontes/lucide.ttf`, que entra
/// como reserva de todas as famílias. Gerados de `silli/fontes/lucide-mapa.json`.
#[allow(dead_code)]
pub mod icone {
    pub const ARROW_RIGHT: char = '\u{e049}';
    pub const COPY: char = '\u{e09e}';
    pub const CHECK: char = '\u{e06c}';
    pub const SLIDERS_HORIZONTAL: char = '\u{e29a}';
    pub const SUN: char = '\u{e178}';
    pub const MOON: char = '\u{e11e}';
    pub const MONITOR: char = '\u{e11d}';
    pub const FOLDER: char = '\u{e0d7}';
    pub const FOLDER_OPEN: char = '\u{e247}';
    pub const FOLDER_PLUS: char = '\u{e0d9}';
    pub const CHEVRON_DOWN: char = '\u{e06d}';
    pub const CHEVRON_RIGHT: char = '\u{e06f}';
    pub const CHEVRON_LEFT: char = '\u{e06e}';
    pub const ELLIPSIS_VERTICAL: char = '\u{e0b7}';
    pub const LOCK: char = '\u{e10b}';
    pub const LOCK_OPEN: char = '\u{e10c}';
    pub const EYE: char = '\u{e0ba}';
    pub const EYE_OFF: char = '\u{e0bb}';
    pub const SCAN_LINE: char = '\u{e258}';
    pub const LOG_IN: char = '\u{e10d}';
    pub const LOG_OUT: char = '\u{e10e}';
    pub const MESSAGE_SQUARE: char = '\u{e117}';
    pub const PAPERCLIP: char = '\u{e12d}';
    pub const VOLUME_2: char = '\u{e1ab}';
    pub const VOLUME_X: char = '\u{e1ac}';
    pub const MAXIMIZE: char = '\u{e112}';
    pub const MINIMIZE: char = '\u{e11a}';
    pub const GAUGE: char = '\u{e1bf}';
    pub const KEYBOARD: char = '\u{e284}';
    pub const MOUSE_POINTER_2: char = '\u{e1c3}';
    pub const MOUSE_POINTER_CLICK: char = '\u{e120}';
    pub const GAMEPAD_2: char = '\u{e0df}';
    pub const TOUCHPAD: char = '\u{e449}';
    pub const HAND: char = '\u{e1d7}';
    pub const CIRCLE_HELP: char = '\u{e082}';
    pub const X: char = '\u{e1b2}';
    pub const DOWNLOAD: char = '\u{e0b2}';
    pub const REFRESH_CW: char = '\u{e145}';
    pub const SHIELD_CHECK: char = '\u{e1ff}';
    pub const SHIELD_ALERT: char = '\u{e1fe}';
    pub const TRASH_2: char = '\u{e18e}';
    pub const PENCIL: char = '\u{e1f9}';
    pub const CLIPBOARD: char = '\u{e085}';
    pub const POWER: char = '\u{e140}';
    pub const SIGNAL: char = '\u{e25f}';
    pub const WIFI_OFF: char = '\u{e1af}';
    pub const CIRCLE_ALERT: char = '\u{e077}';
    pub const INFO: char = '\u{e0f9}';
    pub const SEND: char = '\u{e152}';
    pub const FILE: char = '\u{e0c0}';
    pub const UPLOAD: char = '\u{e19e}';
    pub const MENU: char = '\u{e115}';
    pub const SETTINGS: char = '\u{e154}';
    pub const USER_CHECK: char = '\u{e1a0}';
    pub const USER_X: char = '\u{e1a3}';
    pub const MONITOR_SMARTPHONE: char = '\u{e3a2}';
    pub const COMMAND: char = '\u{e09a}';
    pub const APP_WINDOW: char = '\u{e426}';
}

/// Cores de uma tela, com os nomes de `silli/tokens.json`. O texto e os estados têm contraste de
/// leitura (4,5) sobre os fundos em que aparecem, e o contorno de campos e botões tem pelo menos 3
/// (confere `testes`).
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
    /// Item sob o mouse, linha da lista e avisos que pedem atenção.
    pub destaque: Color32,
    /// Âmbar: o gesto principal da tela.
    pub principal: Color32,
    pub principal_texto: Color32,
    principal_hover: Color32,
    principal_pressionado: Color32,
    secundario_hover: Color32,
    secundario_pressionado: Color32,
    pub perigo_fundo: Color32,
    perigo_hover: Color32,
    indisponivel: Color32,
    indisponivel_texto: Color32,
    pub conectado: Color32,
    pub conectado_fundo: Color32,
    pub erro: Color32,
    pub aviso: Color32,
    pub aviso_fundo: Color32,
    foco: Color32,
    /// Opção marcada (ex.: Touchpad, a qualidade atual).
    pub selecao: Color32,
    sombra: Color32,
    /// Atrás de um diálogo.
    veu: Color32,
    /// Relevo das teclas do painel de teclas.
    pub tecla_relevo: Color32,
    /// Degradê do cartão "Este PC" (do canto de cima à esquerda para o de baixo à direita).
    pub placa_inicio: Color32,
    pub placa_final: Color32,
    /// Contorno do cartão "Este PC": puxado para o âmbar.
    pub placa_borda: Color32,
    /// Traço sob cada grupo de 3 números do código deste PC.
    pub codigo_filete: Color32,
}

/// Grafite azulado, com o âmbar no gesto principal. É o modo padrão.
pub const ESCURA: Paleta = Paleta {
    fundo: Color32::from_rgb(0x10, 0x13, 0x18),
    superficie: Color32::from_rgb(0x19, 0x1E, 0x25),
    campo: Color32::from_rgb(0x12, 0x16, 0x1B),
    texto: Color32::from_rgb(0xF3, 0xF1, 0xEB),
    suave: Color32::from_rgb(0xAD, 0xB6, 0xC2),
    borda: Color32::from_rgb(0x34, 0x3C, 0x47),
    contorno: Color32::from_rgb(0x83, 0x90, 0x9E),
    destaque: Color32::from_rgb(0x24, 0x30, 0x3A),
    principal: Color32::from_rgb(0xFF, 0xB3, 0x5C),
    principal_texto: Color32::from_rgb(0x21, 0x14, 0x06),
    principal_hover: Color32::from_rgb(0xFF, 0xC5, 0x82),
    principal_pressionado: Color32::from_rgb(0xEF, 0x9C, 0x42),
    secundario_hover: Color32::from_rgb(0x26, 0x2F, 0x3A),
    secundario_pressionado: Color32::from_rgb(0x30, 0x3B, 0x47),
    perigo_fundo: Color32::from_rgb(0x3B, 0x24, 0x27),
    perigo_hover: Color32::from_rgb(0x49, 0x28, 0x2C),
    indisponivel: Color32::from_rgb(0x27, 0x2D, 0x36),
    indisponivel_texto: Color32::from_rgb(0xB4, 0xBC, 0xC7),
    conectado: Color32::from_rgb(0x79, 0xD8, 0xB0),
    conectado_fundo: Color32::from_rgb(0x20, 0x35, 0x2F),
    erro: Color32::from_rgb(0xFF, 0x9B, 0x92),
    aviso: Color32::from_rgb(0xFF, 0xC7, 0x80),
    aviso_fundo: Color32::from_rgb(0x3E, 0x2C, 0x1B),
    foco: Color32::from_rgb(0xFF, 0xD1, 0x90),
    selecao: Color32::from_rgb(0x3E, 0x2C, 0x1B),
    sombra: Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x66),
    veu: Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x9C),
    tecla_relevo: Color32::from_rgb(0x10, 0x13, 0x18),
    placa_inicio: Color32::from_rgb(0x28, 0x2B, 0x2D),
    placa_final: Color32::from_rgb(0x19, 0x1E, 0x25),
    placa_borda: Color32::from_rgb(0x50, 0x44, 0x39),
    codigo_filete: Color32::from_rgb(0x82, 0x61, 0x43),
};

/// Papel mineral, com o âmbar queimado no gesto principal.
pub const CLARA: Paleta = Paleta {
    fundo: Color32::from_rgb(0xEF, 0xED, 0xE5),
    superficie: Color32::from_rgb(0xFB, 0xF9, 0xF3),
    campo: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    texto: Color32::from_rgb(0x23, 0x27, 0x21),
    suave: Color32::from_rgb(0x53, 0x5B, 0x59),
    borda: Color32::from_rgb(0xCE, 0xCF, 0xC7),
    contorno: Color32::from_rgb(0x62, 0x6E, 0x6D),
    destaque: Color32::from_rgb(0xE0, 0xE8, 0xE6),
    principal: Color32::from_rgb(0x8C, 0x41, 0x0C),
    principal_texto: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    principal_hover: Color32::from_rgb(0x77, 0x34, 0x08),
    principal_pressionado: Color32::from_rgb(0x65, 0x2A, 0x06),
    secundario_hover: Color32::from_rgb(0xE7, 0xE9, 0xE3),
    secundario_pressionado: Color32::from_rgb(0xD8, 0xDE, 0xD8),
    perigo_fundo: Color32::from_rgb(0xFA, 0xE8, 0xE4),
    perigo_hover: Color32::from_rgb(0xF5, 0xDC, 0xD6),
    indisponivel: Color32::from_rgb(0xDF, 0xE1, 0xDB),
    indisponivel_texto: Color32::from_rgb(0x52, 0x5B, 0x59),
    conectado: Color32::from_rgb(0x22, 0x68, 0x49),
    conectado_fundo: Color32::from_rgb(0xE0, 0xEF, 0xE5),
    erro: Color32::from_rgb(0x8D, 0x33, 0x30),
    aviso: Color32::from_rgb(0x81, 0x42, 0x05),
    aviso_fundo: Color32::from_rgb(0xF7, 0xE7, 0xCB),
    foco: Color32::from_rgb(0x89, 0x40, 0x0C),
    selecao: Color32::from_rgb(0xF3, 0xDF, 0xC4),
    sombra: Color32::from_rgba_premultiplied(0x05, 0x03, 0x01, 0x29),
    veu: Color32::from_rgba_premultiplied(0x09, 0x09, 0x07, 0x73),
    tecla_relevo: Color32::from_rgb(0xC9, 0xCE, 0xC7),
    placa_inicio: Color32::from_rgb(0xF8, 0xEB, 0xD3),
    placa_final: Color32::from_rgb(0xFA, 0xF7, 0xEE),
    placa_borda: Color32::from_rgb(0xD6, 0xB8, 0x8E),
    codigo_filete: Color32::from_rgb(0xB9, 0x82, 0x51),
};

/// Texto sobre o preto em volta da imagem remota (em qualquer modo).
pub const SOBRE_PRETO: Color32 = ESCURA.texto;

/// Altura mínima de botões e campos.
pub const ALTURA: f32 = 36.0;
/// Abaixo desta largura, os controles ficam empilhados.
pub const ESTREITA: f32 = 640.0;
/// Largura máxima de um formulário ou menu.
pub const FORMULARIO: f32 = 480.0;
const RAIO: u8 = 7;
const RAIO_CARTAO: u8 = 12;
/// Menus e janelas que flutuam.
const RAIO_PAINEL: u8 = 16;
const FOCO: f32 = 2.0;
/// Respiro dentro de um cartão.
pub const RESPIRO: i8 = 16;

// ---------------------------------------------------------------- letras

fn negrito(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("negrito".into()))
}

fn mono(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("mono".into()))
}

/// Título de tela ou de seção: Barlow 20/24, peso 600.
pub fn titulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(negrito(20.0))
        .line_height(Some(24.0))
        .color(cor().texto)
}

/// Título de bloco da tela inicial ("Acessar outra tela", "Conexões salvas"): Barlow 26/29, 600.
/// `tamanho` encolhe na janela estreita.
pub fn titulo_de_bloco(s: impl Into<String>, tamanho: f32) -> RichText {
    RichText::new(s)
        .font(negrito(tamanho))
        .line_height(Some((tamanho * 1.12).round()))
        .color(cor().texto)
}

/// Nome no cartão de uma conexão salva: Barlow 19/25, 600.
pub fn nome_de_cartao(s: impl Into<String>, tamanho: f32) -> RichText {
    RichText::new(s)
        .font(negrito(tamanho))
        .line_height(Some((tamanho * 1.3).round()))
        .color(cor().texto)
}

/// Letra de um grupo de 3 números do código deste PC (Space Mono, letras juntas).
pub fn letra_do_codigo(tamanho: f32) -> FontId {
    mono(tamanho)
}

/// O código deste PC desenhado em grupos de 3, cada um com um traço âmbar embaixo, como no kit.
/// `tamanho` é o da letra; se não couber em `largura_max`, encolhe (até 24 px).
pub fn codigo_grande(
    ui: &mut egui::Ui,
    codigo: &str,
    tamanho: f32,
    largura_max: f32,
) -> egui::Response {
    let p = cor();
    let grupos: Vec<&str> = codigo.split_whitespace().collect();
    let monta = |ui: &egui::Ui, tamanho: f32| {
        let galerias: Vec<_> = grupos
            .iter()
            .map(|g| {
                let mut t = egui::text::LayoutJob::default();
                t.append(
                    g,
                    0.0,
                    egui::TextFormat {
                        font_id: mono(tamanho),
                        color: p.texto,
                        extra_letter_spacing: -0.055 * tamanho,
                        line_height: Some((tamanho * 1.12).round()),
                        ..Default::default()
                    },
                );
                ui.fonts_mut(|f| f.layout_job(t))
            })
            .collect();
        let folga = (0.1 * tamanho).round();
        let vao = (0.28 * tamanho).round();
        let largura: f32 = galerias
            .iter()
            .map(|g| g.size().x + 2.0 * folga)
            .sum::<f32>()
            + vao * galerias.len().saturating_sub(1) as f32;
        (galerias, folga, vao, largura)
    };
    let mut medida = monta(ui, tamanho);
    if medida.3 > largura_max {
        let menor = (tamanho * largura_max / medida.3).floor().max(24.0);
        medida = monta(ui, menor);
    }
    let (galerias, folga, vao, largura) = medida;
    let traco = 2.0;
    let baixo = if tamanho >= 50.0 { 4.0 } else { 2.0 };
    let alto = galerias.iter().map(|g| g.size().y).fold(0.0, f32::max) + baixo + traco;
    let (area, r) = ui.allocate_exact_size(egui::vec2(largura, alto), egui::Sense::hover());
    let mut x = area.left();
    for g in galerias {
        let w = g.size().x + 2.0 * folga;
        let regua =
            egui::Rect::from_min_size(egui::pos2(x, area.bottom() - traco), egui::vec2(w, traco));
        ui.painter().rect_filled(regua, 0.0, p.codigo_filete);
        ui.painter()
            .galley(egui::pos2(x + folga, area.top()), g, p.texto);
        x += w + vao;
    }
    r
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

/// Apoio, detalhes e dicas: 13/17, na cor suave.
pub fn rotulo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .size(13.0)
        .line_height(Some(17.0))
        .color(cor().suave)
}

/// Rótulo de campo: 14/18, peso 600, na cor do texto.
pub fn rotulo_de_campo(s: impl Into<String>) -> RichText {
    RichText::new(s)
        .font(negrito(14.0))
        .line_height(Some(18.0))
        .color(cor().texto)
}

/// Ícone solto (sem botão), no tamanho de controle.
pub fn simbolo(c: char, cor: Color32) -> RichText {
    RichText::new(c.to_string()).font(negrito(16.0)).color(cor)
}

/// Barlow no texto, Space Mono nos códigos e a Lucide como reserva de todas (os ícones são letras
/// dela). Depois vêm as letras do próprio egui, para símbolos que nenhuma tem.
fn fontes() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    let reserva = f.families[&FontFamily::Proportional].clone();
    let dados: [(&str, &'static [u8]); 4] = [
        (
            "barlow",
            include_bytes!("../../../silli/fontes/Barlow-Regular.ttf"),
        ),
        (
            "barlow-600",
            include_bytes!("../../../silli/fontes/Barlow-SemiBold.ttf"),
        ),
        (
            "space-mono",
            include_bytes!("../../../silli/fontes/SpaceMono-Regular.ttf"),
        ),
        ("lucide", include_bytes!("../../../silli/fontes/lucide.ttf")),
    ];
    for (nome, bytes) in dados {
        let d = egui::FontData::from_static(bytes);
        f.font_data.insert(nome.into(), Arc::new(d));
    }
    let familias = [
        ("barlow", FontFamily::Proportional),
        ("barlow-600", FontFamily::Name("negrito".into())),
        ("space-mono", FontFamily::Monospace),
        ("space-mono", FontFamily::Name("mono".into())),
    ];
    for (nome, uso) in familias {
        let mut lista = vec![nome.to_string(), "lucide".to_string()];
        lista.extend(reserva.iter().cloned());
        f.families.insert(uso, lista);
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
    Some(
        std::path::PathBuf::from(base)
            .join("Silli")
            .join("tema.txt"),
    )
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
            (Small, FontId::proportional(13.0)),
            (Body, FontId::proportional(14.0)),
            (Monospace, FontId::monospace(14.0)),
            (Button, negrito(14.0)),
            (Heading, negrito(20.0)),
        ]
        .into();
        s.animation_time = if MOVIMENTO_REDUZIDO.load(Ordering::Relaxed) {
            0.0
        } else {
            0.10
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
        v.window_corner_radius = CornerRadius::same(RAIO_PAINEL);
        v.menu_corner_radius = CornerRadius::same(RAIO_CARTAO);
        v.window_shadow = sombra_modal(&p);
        v.popup_shadow = sombra(&p);
        v.window_highlight_topmost = false;
        v.faint_bg_color = p.destaque;
        v.extreme_bg_color = p.campo;
        v.code_bg_color = p.campo;
        v.text_edit_bg_color = Some(p.campo);
        v.hyperlink_color = p.texto;
        v.warn_fg_color = p.erro;
        v.error_fg_color = p.erro;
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
            w.bg_fill = p.secundario_hover;
            w.weak_bg_fill = p.secundario_hover;
        }
        // Caixa de marcar e interruptor ligados: âmbar com o sinal escuro.
        v.selection.bg_fill = p.principal;
        v.selection.stroke = Stroke::new(2.0, p.principal_texto);
        s.visuals = v;
    });
}

/// O que flutua (menus, avisos): 0 8 24.
fn sombra(p: &Paleta) -> egui::Shadow {
    egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: p.sombra,
    }
}

/// Diálogos e janelas: 0 16 48.
fn sombra_modal(p: &Paleta) -> egui::Shadow {
    egui::Shadow {
        offset: [0, 16],
        blur: 48,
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

/// O que se abre acima da tela tem sombra e cantos de painel.
pub fn painel() -> Frame {
    cartao()
        .corner_radius(RAIO_PAINEL)
        .inner_margin(20)
        .shadow(sombra_modal(cor()))
}

/// Faixa de cima: o fundo da tela, separada por uma linha.
pub fn faixa() -> Frame {
    Frame::new().fill(cor().fundo)
}

/// Diálogo que segura a atenção: véu escuro atrás.
pub fn dialogo(id: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .frame(painel())
        .backdrop_color(cor().veu)
}

/// Linha com tudo centralizado na altura de um botão principal.
pub fn linha<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let tamanho = egui::vec2(ui.available_width(), ALTURA);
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
        ui.spacing_mut().item_spacing.x = 6.0;
        let (area, _) = ui.allocate_exact_size(egui::vec2(8.0, 20.0), egui::Sense::hover());
        ui.painter().circle_filled(area.center(), 3.5, cor);
        ui.add(egui::Label::new(texto(s).color(cor)).wrap())
    })
    .inner
}

/// Chip de estado (Conectado, Conectando…, Interrompido): pílula com ponto e rótulo.
pub fn chip(
    ui: &mut egui::Ui,
    cor: Color32,
    fundo: Color32,
    s: impl Into<String>,
) -> egui::Response {
    Frame::new()
        .fill(fundo)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.horizontal(|ui| {
                let (area, _) = ui.allocate_exact_size(egui::vec2(7.0, 18.0), egui::Sense::hover());
                ui.painter().circle_filled(area.center(), 3.5, cor);
                ui.label(RichText::new(s).font(negrito(13.0)).color(cor))
            })
            .inner
        })
        .inner
}

/// Aba de pasta das conexões salvas: nome e quantidade; a atual em âmbar sobre a seleção.
pub fn aba(ui: &mut egui::Ui, nome: &str, n: usize, atual: bool, pequena: bool) -> egui::Response {
    let p = cor();
    let (letra, conta, lado, altura) = if pequena {
        (13.0, 11.0, 7.0, 34.0)
    } else {
        (15.0, 12.0, 10.0, ALTURA)
    };
    let tinta = if atual { p.principal } else { p.texto };
    let mut t = egui::text::LayoutJob::default();
    let formato = |fonte: FontId, c: Color32| egui::TextFormat {
        font_id: fonte,
        color: c,
        valign: egui::Align::Center,
        ..Default::default()
    };
    t.append(nome, 0.0, formato(negrito(letra), tinta));
    t.append(
        &n.to_string(),
        if pequena { 4.0 } else { 7.0 },
        formato(mono(conta), if atual { p.principal } else { p.suave }),
    );
    let letras = ui.fonts_mut(|f| f.layout_job(t));
    let tamanho = egui::vec2(letras.size().x + 2.0 * lado, altura);
    let (area, r) = ui.allocate_exact_size(tamanho, egui::Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, true, atual, format!("{nome} ({n})"))
    });
    let fundo = if atual {
        p.selecao
    } else if r.hovered() {
        p.secundario_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(area, RAIO, fundo);
    if atual && r.hovered() {
        ui.painter().rect_stroke(
            area,
            RAIO,
            Stroke::new(1.0, p.principal),
            StrokeKind::Inside,
        );
    }
    ui.painter()
        .galley(area.center() - letras.size() / 2.0, letras, tinta);
    if r.has_focus() {
        anel_de_foco(ui, area, RAIO);
    }
    r
}

/// Botão quadrado de 36 px com a seta âmbar sobre a seleção: "Conectar" no cartão de uma conexão.
pub fn seta_de_conectar(ui: &mut egui::Ui, descricao: &str) -> egui::Response {
    let p = cor();
    let ligado = ui.is_enabled();
    let (area, r) = ui.allocate_exact_size(egui::vec2(ALTURA, ALTURA), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ligado, descricao));
    let (fundo, tinta) = if ligado {
        (p.selecao, p.principal)
    } else {
        (p.indisponivel, p.indisponivel_texto)
    };
    ui.painter().rect_filled(area, RAIO, fundo);
    if ligado && r.hovered() {
        ui.painter().rect_stroke(
            area,
            RAIO,
            Stroke::new(1.0, p.principal),
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        icone::ARROW_RIGHT,
        negrito(17.0),
        tinta,
    );
    if r.has_focus() {
        anel_de_foco(ui, area, RAIO);
    }
    r
}

/// Escolha entre poucas opções lado a lado (ex.: Escuro / Claro), numa moldura só. Devolve a
/// opção clicada.
pub fn segmentos(ui: &mut egui::Ui, opcoes: &[(char, &str)], atual: usize) -> Option<usize> {
    let p = cor();
    let mut escolhida = None;
    Frame::new()
        .fill(p.fundo)
        .stroke(Stroke::new(1.0, p.borda))
        .corner_radius(RAIO)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // Numa linha da direita para a esquerda, a ordem se inverte: desenha de trás para
                // a frente para que a primeira opção continue à esquerda.
                let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
                let mut ordem: Vec<(usize, &(char, &str))> = opcoes.iter().enumerate().collect();
                if rtl {
                    ordem.reverse();
                }
                for (i, (sinal, nome)) in ordem {
                    let marcado = i == atual;
                    let b = Botao::novo(Tipo::Item, *nome)
                        .icone(*sinal)
                        .marcado(marcado)
                        .segmento();
                    if ui.add(b).clicked() && !marcado {
                        escolhida = Some(i);
                    }
                }
            });
        });
    escolhida
}

/// Liga/desliga em forma de chave (40 × 22): âmbar quando ligada.
pub fn chave(ui: &mut egui::Ui, ligada: &mut bool, descricao: &str) -> egui::Response {
    let p = cor();
    let (area, mut r) = ui.allocate_exact_size(egui::vec2(44.0, ALTURA), egui::Sense::click());
    if r.clicked() {
        *ligada = !*ligada;
        r.mark_changed();
    }
    let ativo = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ativo, *ligada, descricao));
    let trilho = egui::Rect::from_center_size(area.center(), egui::vec2(40.0, 22.0));
    let (fundo, bolinha, contorno) = if *ligada {
        (p.principal, p.principal_texto, p.principal)
    } else {
        (p.campo, p.suave, p.contorno)
    };
    ui.painter().rect_filled(trilho, 11, fundo);
    ui.painter()
        .rect_stroke(trilho, 11, Stroke::new(1.0, contorno), StrokeKind::Inside);
    let x = if *ligada {
        trilho.right() - 11.0
    } else {
        trilho.left() + 11.0
    };
    ui.painter()
        .circle_filled(egui::pos2(x, trilho.center().y), 7.0, bolinha);
    if r.has_focus() {
        anel_de_foco(ui, trilho, 11);
    }
    r
}

/// Tecla de atalho (ex.: Ctrl+Alt+L): Space Mono 11 sobre o fundo, contorno fino.
pub fn tecla_de_atalho(ui: &mut egui::Ui, s: &str) -> egui::Response {
    let p = cor();
    Frame::new()
        .fill(p.fundo)
        .stroke(Stroke::new(1.0, p.borda))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(5, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(s).font(mono(11.0)).color(p.suave))
        })
        .inner
}

/// Painel das Configurações: superfície, cantos de 12 e um cabeçalho de 46 px com ícone âmbar.
pub fn painel_de_ajustes<R>(
    ui: &mut egui::Ui,
    sinal: char,
    nome: &str,
    f: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p = cor();
    Frame::new()
        .fill(p.superficie)
        .stroke(Stroke::new(1.0, p.borda))
        .corner_radius(RAIO_CARTAO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let topo = egui::vec2(ui.available_width(), 46.0);
            let meio = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(topo, meio, |ui| {
                ui.set_min_height(46.0);
                ui.add_space(16.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(simbolo(sinal, p.principal));
                ui.label(RichText::new(nome).font(negrito(16.0)).color(p.texto));
            });
            separador(ui);
            f(ui)
        })
        .inner
}

/// Linha fina de borda a borda (entre as opções de um painel).
pub fn separador(ui: &mut egui::Ui) {
    let largura = ui.available_width();
    let (area, _) = ui.allocate_exact_size(egui::vec2(largura, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(area, 0.0, cor().borda);
}

/// Uma opção dentro de um painel: 12 × 16 de respiro.
pub fn ajuste<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::new()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            f(ui)
        })
        .inner
}

/// Nome de uma opção (16/600) e a explicação embaixo (13, suave).
pub fn nome_do_ajuste(ui: &mut egui::Ui, nome: &str, explica: &[&str]) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(
            RichText::new(nome)
                .font(negrito(16.0))
                .line_height(Some(20.0))
                .color(cor().texto),
        );
        for e in explica {
            ui.add(egui::Label::new(rotulo(*e)).wrap());
        }
    });
}

/// Faixa de alerta (senha bloqueada, sem internet): fundo e letra do estado, ícone de 18, título
/// 16/20 e corpo 14/20; `f` desenha as ações embaixo.
pub fn faixa_de_alerta<R>(
    ui: &mut egui::Ui,
    tinta: Color32,
    fundo: Color32,
    sinal: char,
    titulo: &str,
    corpo: &str,
    f: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    Frame::new()
        .fill(fundo)
        .corner_radius(RAIO)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(sinal.to_string()).size(18.0).color(tinta));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(
                        RichText::new(titulo)
                            .font(negrito(16.0))
                            .line_height(Some(20.0))
                            .color(tinta),
                    );
                    if !corpo.is_empty() {
                        ui.add(egui::Label::new(texto(corpo).color(cor().texto)).wrap());
                    }
                    ui.add_space(4.0);
                    f(ui)
                })
                .inner
            })
            .inner
        })
        .inner
}

/// Placa quadrada com um ícone (topo de diálogo, lista vazia): 44 × 44, raio 12.
pub fn placa_de_icone(ui: &mut egui::Ui, sinal: char, fundo: Color32, tinta: Color32) {
    let (area, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
    ui.painter().rect_filled(area, RAIO_CARTAO, fundo);
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        sinal,
        negrito(22.0),
        tinta,
    );
}

/// Tentativa em andamento (ex.: "Conectando…"): 36 px de altura em `aviso_fundo` e `aviso`, com
/// o ícone de girar.
pub fn progresso(ui: &mut egui::Ui, s: &str) -> egui::Response {
    let p = cor();
    let mut t = egui::text::LayoutJob::default();
    let formato = |fonte: FontId| egui::TextFormat {
        font_id: fonte,
        color: p.aviso,
        valign: egui::Align::Center,
        ..Default::default()
    };
    t.append(&icone::REFRESH_CW.to_string(), 0.0, formato(negrito(14.0)));
    t.append(s, 8.0, formato(negrito(14.0)));
    let letras = ui.fonts_mut(|f| f.layout_job(t));
    let tamanho = egui::vec2(letras.size().x + 24.0, ALTURA);
    let (area, r) = ui.allocate_exact_size(tamanho, egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, s));
    ui.painter().rect_filled(area, RAIO, p.aviso_fundo);
    ui.painter()
        .galley(area.center() - letras.size() / 2.0, letras, p.aviso);
    r
}

/// Barlow 600 no tamanho pedido (títulos de diálogo).
pub fn letra_do_titulo(tamanho: f32) -> FontId {
    negrito(tamanho)
}

/// O atalho de uma linha de menu, desenhado como tecla na ponta direita da linha.
pub fn atalho_no_item(ui: &egui::Ui, linha: &egui::Response, s: &str) {
    let p = cor();
    let galeria = ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), mono(11.0), p.suave));
    let tamanho = galeria.size() + egui::vec2(10.0, 4.0);
    let area = egui::Rect::from_min_size(
        egui::pos2(
            linha.rect.right() - 10.0 - tamanho.x,
            linha.rect.center().y - tamanho.y / 2.0,
        ),
        tamanho,
    );
    ui.painter().rect_filled(area, 4, p.fundo);
    ui.painter()
        .rect_stroke(area, 4, Stroke::new(1.0, p.borda), StrokeKind::Inside);
    ui.painter()
        .galley(area.min + egui::vec2(5.0, 2.0), galeria, p.suave);
}

/// Selo de estado dentro de um cartão (ex.: "Pronto para receber acesso"): cantos de 5 px,
/// ponto e rótulo 13/600. Desenhado à mão para não herdar a direção de quem o chama.
pub fn selo(
    ui: &mut egui::Ui,
    cor_letra: Color32,
    fundo: Color32,
    s: impl Into<String>,
    pequeno: bool,
) -> egui::Response {
    let (x, y, letra) = if pequeno {
        (6.0, 3.0, 12.0)
    } else {
        (9.0, 5.0, 13.0)
    };
    let galeria = ui.fonts_mut(|f| f.layout_no_wrap(s.into(), negrito(letra), cor_letra));
    let ponto = 7.0;
    let tamanho = egui::vec2(
        x + ponto + 7.0 + galeria.size().x + x,
        galeria.size().y.max(17.0) + 2.0 * y,
    );
    let (area, r) = ui.allocate_exact_size(tamanho, egui::Sense::hover());
    ui.painter().rect_filled(area, 5, fundo);
    ui.painter().circle_filled(
        egui::pos2(area.left() + x + ponto / 2.0, area.center().y),
        3.5,
        cor_letra,
    );
    let onde = egui::pos2(
        area.left() + x + ponto + 7.0,
        area.center().y - galeria.size().y / 2.0,
    );
    ui.painter().galley(onde, galeria, cor_letra);
    r
}

/// Retângulo de cantos redondos pintado com um degradê em diagonal (`angulo` em graus, como no
/// CSS: 90 = da esquerda para a direita, 180 = de cima para baixo). Só os cantos em `cantos`.
pub fn degrade(
    area: egui::Rect,
    cantos: CornerRadius,
    de: Color32,
    para: Color32,
    angulo: f32,
) -> egui::Shape {
    let a = angulo.to_radians();
    let dir = egui::vec2(a.sin(), -a.cos());
    let meia = (area.width() * dir.x.abs() + area.height() * dir.y.abs()) / 2.0;
    let centro = area.center();
    let cor_em = |q: egui::Pos2| {
        let t = (((q - centro).dot(dir) / meia.max(1.0)) + 1.0) / 2.0;
        lerp_cor(de, para, t.clamp(0.0, 1.0))
    };
    let mut pontos = Vec::new();
    let canto = |c: egui::Pos2, r: f32, inicio: f32, pontos: &mut Vec<egui::Pos2>| {
        if r <= 0.0 {
            pontos.push(c);
            return;
        }
        for i in 0..=8 {
            let t = (inicio + 90.0 * i as f32 / 8.0).to_radians();
            pontos.push(c + egui::vec2(t.cos(), t.sin()) * r);
        }
    };
    let (nw, ne, se, sw) = (
        f32::from(cantos.nw),
        f32::from(cantos.ne),
        f32::from(cantos.se),
        f32::from(cantos.sw),
    );
    let (l, r, t, b) = (area.left(), area.right(), area.top(), area.bottom());
    if nw > 0.0 {
        canto(egui::pos2(l + nw, t + nw), nw, 180.0, &mut pontos)
    } else {
        pontos.push(egui::pos2(l, t))
    }
    if ne > 0.0 {
        canto(egui::pos2(r - ne, t + ne), ne, 270.0, &mut pontos)
    } else {
        pontos.push(egui::pos2(r, t))
    }
    if se > 0.0 {
        canto(egui::pos2(r - se, b - se), se, 0.0, &mut pontos)
    } else {
        pontos.push(egui::pos2(r, b))
    }
    if sw > 0.0 {
        canto(egui::pos2(l + sw, b - sw), sw, 90.0, &mut pontos)
    } else {
        pontos.push(egui::pos2(l, b))
    }
    let mut malha = egui::Mesh::default();
    malha.colored_vertex(centro, cor_em(centro));
    for q in &pontos {
        malha.colored_vertex(*q, cor_em(*q));
    }
    let n = pontos.len() as u32;
    for i in 0..n {
        malha.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    egui::Shape::mesh(malha)
}

fn lerp_cor(a: Color32, b: Color32, t: f32) -> Color32 {
    let [ar, ag, ab, aa] = a.to_array();
    let [br, bg, bb, ba] = b.to_array();
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(ar, br), m(ag, bg), m(ab, bb), m(aa, ba))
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
    /// Âmbar cheio: o gesto principal da tela.
    Principal,
    /// Contorno fino, fundo transparente.
    Secundario,
    /// Encerrar e sair: vermelho com fundo próprio.
    Perigo,
    /// Linha de menu: sem contorno, texto à esquerda, fundo de destaque no mouse.
    Item,
    /// Dentro de um `grupo` da barra: sem contorno próprio (o grupo tem um só), fundo de
    /// destaque no mouse.
    Ferramenta,
}

/// Botão do kit. Desabilitar com `ui.add_enabled(false, …)`.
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
    /// Ícone antes do texto (ver `icone`).
    icone: Option<char>,
    altura: Option<f32>,
    /// Dentro de `segmentos`: centralizado, cantos de 5.
    segmento: bool,
}

pub fn principal(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Principal, rotulo)
}

pub fn secundario(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Secundario, rotulo)
}

/// Encerrar sessão, sair do silli, recusar acesso.
pub fn perigo(rotulo: impl Into<String>) -> Botao {
    Botao::novo(Tipo::Perigo, rotulo)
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
            icone: None,
            altura: None,
            segmento: false,
        }
    }

    /// Abre um menu (seta para baixo depois do texto).
    pub fn seta(mut self) -> Self {
        self.seta = true;
        self
    }

    fn segmento(mut self) -> Self {
        self.segmento = true;
        self
    }

    /// Mais alto que o padrão (36), para acompanhar campos de 42.
    pub fn altura(mut self, altura: f32) -> Self {
        self.altura = Some(altura);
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

    /// Ícone da Lucide antes do texto (`tema::icone::*`). Sem texto, o botão fica quadrado.
    pub fn icone(mut self, c: char) -> Self {
        self.icone = Some(c);
        self
    }
}

impl egui::Widget for Botao {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let p = cor();
        let ligado = ui.is_enabled();
        let item = self.tipo == Tipo::Item && !self.segmento;
        let ferramenta = self.tipo == Tipo::Ferramenta;
        // Seta de menu: 8 px de desenho + 6 px de folga depois do texto.
        let seta = if self.seta { 14.0 } else { 0.0 };
        let marcado = self.marcado == Some(true);
        let letra = match (ligado, self.tipo) {
            (false, _) => p.indisponivel_texto,
            (true, Tipo::Principal) => p.principal_texto,
            (true, Tipo::Item) if self.segmento && self.marcado == Some(true) => p.principal,
            (true, Tipo::Perigo) => p.erro,
            (true, _) => p.texto,
        };
        // Só o ícone (ou um sinal de uma letra): botão quadrado.
        let sinal = self.rotulo.chars().count() <= 1;
        let lado = if sinal { 6.0 } else { 14.0 };
        let largura_max = self.largura.unwrap_or(ui.available_width()).max(ALTURA);
        let quebra = (largura_max - 2.0 * lado - seta).max(1.0);
        let mut trabalho = egui::text::LayoutJob::default();
        trabalho.wrap.max_width = quebra;
        let formato = |fonte: FontId| egui::TextFormat {
            font_id: fonte,
            color: letra,
            line_height: Some(20.0),
            valign: egui::Align::Center,
            ..Default::default()
        };
        if let Some(c) = self.icone {
            trabalho.append(&c.to_string(), 0.0, formato(negrito(17.0)));
        }
        if !self.rotulo.is_empty() {
            let antes = if self.icone.is_some() { 8.0 } else { 0.0 };
            trabalho.append(&self.rotulo, antes, formato(negrito(14.0)));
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
            (letras.size().y + 16.0).max(self.altura.unwrap_or(ALTURA))
        };
        let (area, r) = ui.allocate_exact_size(egui::vec2(largura, altura), egui::Sense::click());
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
        let sobre = ligado && r.hovered();
        let fundo = match (ligado, self.tipo) {
            (false, Tipo::Item | Tipo::Ferramenta) => Color32::TRANSPARENT,
            (false, _) => p.indisponivel,
            (true, Tipo::Principal) if pressionado => p.principal_pressionado,
            (true, Tipo::Principal) if sobre => p.principal_hover,
            (true, Tipo::Principal) => p.principal,
            (true, Tipo::Perigo) if sobre => p.perigo_hover,
            (true, Tipo::Perigo) => p.perigo_fundo,
            (true, _) if marcado => p.selecao,
            (true, _) if pressionado => p.secundario_pressionado,
            (true, _) if sobre => p.secundario_hover,
            (true, _) => Color32::TRANSPARENT,
        };
        let raio = CornerRadius::same(if ferramenta || self.segmento {
            RAIO - 2
        } else {
            RAIO
        });
        ui.painter().rect_filled(area, raio, fundo);
        let contorno = match self.tipo {
            _ if !ligado => None,
            Tipo::Secundario if marcado => Some(p.principal),
            Tipo::Secundario => Some(p.contorno),
            Tipo::Perigo => Some(p.erro),
            Tipo::Item | Tipo::Ferramenta if marcado => Some(p.principal),
            _ => None,
        };
        if let Some(c) = contorno {
            ui.painter()
                .rect_stroke(area, raio, Stroke::new(1.0, c), StrokeKind::Inside);
        }
        let onde = if item {
            egui::pos2(area.left() + lado, area.center().y - letras.size().y / 2.0)
        } else {
            area.center() - letras.size() / 2.0 - egui::vec2(seta / 2.0, 0.0)
        };
        if self.seta {
            // "v" de 8 × 4 px logo depois do texto.
            let x = onde.x + letras.size().x + 6.0;
            let y = area.center().y - 1.0;
            let traco = Stroke::new(1.5, letra);
            let pontos = [
                egui::pos2(x, y - 2.0),
                egui::pos2(x + 4.0, y + 2.0),
                egui::pos2(x + 8.0, y - 2.0),
            ];
            ui.painter().line_segment([pontos[0], pontos[1]], traco);
            ui.painter().line_segment([pontos[1], pontos[2]], traco);
        }
        if item && marcado {
            // A opção atual leva o sinal de marcado na direita.
            let c = egui::pos2(area.right() - lado - 6.0, area.center().y);
            ui.painter().text(
                c,
                egui::Align2::CENTER_CENTER,
                icone::CHECK,
                negrito(16.0),
                p.principal,
            );
        }
        ui.painter().galley(onde, letras, letra);
        if r.has_focus() {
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
    ui.painter().vline(
        area.center().x,
        area.y_range(),
        Stroke::new(1.0, cor().borda),
    );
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
    campo_com_letra(ui, nome, editor, erro, FontId::proportional(14.0))
}

fn campo_com_letra(
    ui: &mut egui::Ui,
    nome: &str,
    editor: egui::TextEdit<'_>,
    erro: Option<&str>,
    letra: FontId,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let etiqueta = ui.label(rotulo_de_campo(nome));
        let r = campo_sem_rotulo(ui, editor.font(letra), erro.is_some()).labelled_by(etiqueta.id);
        if let Some(erro) = erro {
            ui.add(egui::Label::new(rotulo(erro).color(cor().erro)).wrap());
        }
        r
    })
    .inner
}

/// Campo da tela inicial: rótulo com uma nota em cinza ao lado (ex.: "opcional"), altura própria
/// (42 px, 38 na janela estreita) e, na senha, o olho para mostrar o que foi digitado.
#[allow(clippy::too_many_arguments)]
pub fn campo_alto(
    ui: &mut egui::Ui,
    nome: &str,
    nota: Option<&str>,
    editor: egui::TextEdit<'_>,
    erro: Option<&str>,
    codigo: bool,
    altura: f32,
    olho: Option<&mut bool>,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let etiqueta = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let e = ui.label(rotulo_de_campo(nome));
                if let Some(n) = nota {
                    ui.label(RichText::new(n).size(13.0).color(cor().suave));
                }
                e
            })
            .inner;
        let p = cor();
        let ligado = ui.is_enabled();
        let direita: i8 = if olho.is_some() { 40 } else { 11 };
        let letra = if codigo {
            mono(if altura >= 40.0 { 16.0 } else { 14.0 })
        } else {
            FontId::proportional(if altura >= 40.0 { 15.0 } else { 14.0 })
        };
        let moldura = Frame::new()
            .fill(if ligado { p.campo } else { p.indisponivel })
            .stroke(Stroke::new(
                1.0,
                if erro.is_some() { p.erro } else { p.contorno },
            ))
            .corner_radius(RAIO)
            .inner_margin(Margin {
                left: 11,
                right: direita,
                top: 6,
                bottom: 6,
            });
        let r = ui
            .add(
                editor
                    .font(letra)
                    .text_color(if ligado {
                        p.texto
                    } else {
                        p.indisponivel_texto
                    })
                    .frame(moldura)
                    .desired_width(f32::INFINITY)
                    .min_size(egui::vec2(0.0, altura))
                    .align(egui::Align2::LEFT_CENTER),
            )
            .labelled_by(etiqueta.id);
        if r.has_focus() {
            anel_de_foco(ui, r.rect, RAIO);
        }
        if let Some(ver) = olho {
            let lado = altura - 8.0;
            let area = egui::Rect::from_min_size(
                egui::pos2(r.rect.right() - lado - 4.0, r.rect.center().y - lado / 2.0),
                egui::vec2(lado, lado),
            );
            let (sinal, dica) = if *ver {
                (icone::EYE_OFF, "Esconder a senha")
            } else {
                (icone::EYE, "Mostrar a senha")
            };
            let b = ui.put(area, ferramenta("").icone(sinal).descricao(dica));
            if b.on_hover_text(dica).clicked() {
                *ver = !*ver;
            }
        }
        if let Some(erro) = erro {
            ui.add(egui::Label::new(rotulo(erro).color(p.erro)).wrap());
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
            .text_color(if ligado {
                p.texto
            } else {
                p.indisponivel_texto
            })
            .frame(moldura)
            .min_size(egui::vec2(0.0, ALTURA))
            .align(egui::Align2::LEFT_CENTER),
    );
    if r.has_focus() {
        anel_de_foco(ui, r.rect, RAIO);
    }
    r
}

/// Caixa de marcar: 18 px, âmbar com o sinal escuro quando marcada; o rótulo fica sempre na cor do
/// texto. Clique no rótulo também marca.
pub fn marcador(ui: &mut egui::Ui, ligado: &mut bool, s: &str) -> egui::Response {
    let p = cor();
    let ativo = ui.is_enabled();
    let lado = 18.0;
    let letras = ui.fonts_mut(|f| {
        let mut t = egui::text::LayoutJob::simple(
            s.to_string(),
            FontId::proportional(14.0),
            if ativo { p.texto } else { p.indisponivel_texto },
            (ui.available_width() - lado - 8.0).max(40.0),
        );
        for sec in &mut t.sections {
            sec.format.line_height = Some(20.0);
        }
        f.layout_job(t)
    });
    let tamanho = egui::vec2(lado + 8.0 + letras.size().x, letras.size().y.max(28.0));
    let (area, mut r) = ui.allocate_exact_size(tamanho, egui::Sense::click());
    if r.clicked() {
        *ligado = !*ligado;
        r.mark_changed();
    }
    let marcado = *ligado;
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ativo, marcado, s));
    if ui.is_rect_visible(area) {
        let caixa = egui::Rect::from_min_size(
            egui::pos2(area.left(), area.center().y - lado / 2.0),
            egui::vec2(lado, lado),
        );
        let sobre = ativo && r.hovered();
        let (fundo, traco) = match (ativo, marcado) {
            (false, _) => (p.indisponivel, p.indisponivel_texto),
            (true, true) => (
                if sobre {
                    p.principal_hover
                } else {
                    p.principal
                },
                p.principal,
            ),
            (true, false) => (if sobre { p.secundario_hover } else { p.campo }, p.contorno),
        };
        ui.painter()
            .rect_filled(caixa, CornerRadius::same(4), fundo);
        ui.painter().rect_stroke(
            caixa,
            CornerRadius::same(4),
            Stroke::new(1.0, traco),
            StrokeKind::Inside,
        );
        if marcado {
            let c = caixa.center();
            let sinal = Stroke::new(
                2.0,
                if ativo {
                    p.principal_texto
                } else {
                    p.indisponivel_texto
                },
            );
            ui.painter().line(
                vec![
                    c + egui::vec2(-4.5, 0.0),
                    c + egui::vec2(-1.5, 3.5),
                    c + egui::vec2(4.5, -3.5),
                ],
                sinal,
            );
        }
        let onde = egui::pos2(caixa.right() + 8.0, area.center().y - letras.size().y / 2.0);
        ui.painter().galley(onde, letras, p.texto);
        if r.has_focus() {
            anel_de_foco(ui, caixa, 4);
        }
    }
    r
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

    /// As paletas são as de `silli/tokens.json` (a fonte da verdade do kit).
    #[test]
    fn cores_sao_as_do_kit() {
        let json = include_str!("../../../silli/tokens.json");
        let bloco = |modo: &str| {
            let i = json.find(&format!("\"{modo}\": {{")).expect(modo);
            &json[i..i + json[i..].find('}').unwrap()]
        };
        for (modo, p) in [("escuro", ESCURA), ("claro", CLARA)] {
            let b = bloco(modo);
            for (nome, c) in [
                ("fundo", p.fundo),
                ("superficie", p.superficie),
                ("campo", p.campo),
                ("texto", p.texto),
                ("suave", p.suave),
                ("contorno", p.contorno),
                ("principal", p.principal),
                ("principal_texto", p.principal_texto),
                ("conectado", p.conectado),
                ("erro", p.erro),
                ("foco", p.foco),
                ("selecao", p.selecao),
                ("placa_inicio", p.placa_inicio),
                ("placa_final", p.placa_final),
                ("placa_borda", p.placa_borda),
                ("codigo_filete", p.codigo_filete),
            ] {
                let [r, g, b2, _] = c.to_array();
                let linha = format!("\"{nome}\": \"#{r:02X}{g:02X}{b2:02X}\"");
                assert!(b.contains(&linha), "{modo}: {linha}");
            }
        }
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
        assert_eq!(area("Conectar").height(), ALTURA);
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
