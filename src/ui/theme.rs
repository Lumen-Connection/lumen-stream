//! Aplicação do tema: guarda as cores em uso, estiliza o egui e oferece os
//! componentes básicos (botões, cartões, cabeçalhos) que as telas compartilham.
//! O catálogo de paletas e o cálculo de contraste ficam em `palettes`.

use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, CornerRadius, FontFamily, FontId, RichText, Stroke};

use crate::ui::palettes::{self, Colors};
use crate::ui::skins::{self, Skin};

static COMPACT: AtomicBool = AtomicBool::new(false);
/// Cores em uso. Trocadas inteiras por `activate`, então um frame nunca mistura
/// duas paletas.
static ACTIVE: RwLock<Option<Colors>> = RwLock::new(None);

pub fn set_compact(c: bool) {
    COMPACT.store(c, Ordering::Relaxed);
}

pub fn is_compact() -> bool {
    COMPACT.load(Ordering::Relaxed)
}

pub fn colors() -> Colors {
    ACTIVE.read().unwrap().unwrap_or_else(|| {
        let seed = palettes::by_id(palettes::DEFAULT_DARK).expect("tema padrão").seed;
        Colors::from_seed(&seed, None, false)
    })
}

/// Passa a usar `c` em toda a interface.
pub fn activate(ctx: &egui::Context, c: Colors) {
    *ACTIVE.write().unwrap() = Some(c);
    apply(ctx);
}

/// Se o sistema pede animações. Quem as desliga no Windows não as vê aqui também.
pub fn motion() -> bool {
    #[cfg(windows)]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SystemParametersInfoW(action: u32, param: u32, out: *mut std::ffi::c_void, flags: u32) -> i32;
            }
            const GET_CLIENT_AREA_ANIMATION: u32 = 0x1042;
            let mut on: i32 = 1;
            // SAFETY: esta ação só escreve um BOOL (i32) no ponteiro, que vive até o fim da chamada.
            let ok = unsafe { SystemParametersInfoW(GET_CLIENT_AREA_ANIMATION, 0, (&raw mut on).cast(), 0) };
            ok == 0 || on != 0
        })
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn bg_app() -> Color32 {
    colors().bg
}
pub fn bg_sidebar() -> Color32 {
    colors().sidebar
}
pub fn bg_card() -> Color32 {
    colors().card
}
pub fn bg_card_hover() -> Color32 {
    colors().hover
}
pub fn bg_input() -> Color32 {
    colors().input
}
pub fn border() -> Color32 {
    colors().border
}
/// Destaque para **preencher**. Para escrever com ele, use `accent_text`.
pub fn accent() -> Color32 {
    colors().accent
}
pub fn accent_text() -> Color32 {
    colors().accent_text
}
pub fn accent_soft() -> Color32 {
    colors().accent_soft
}
pub fn on_accent() -> Color32 {
    colors().on_accent
}
pub fn text() -> Color32 {
    colors().text
}
pub fn text_muted() -> Color32 {
    colors().muted
}
pub fn text_faint() -> Color32 {
    colors().faint
}
pub fn danger() -> Color32 {
    colors().danger
}

/// Família em negrito. O `.strong()` do egui só troca a cor; o peso de verdade
/// vem de uma fonte própria (ver `install_fonts`).
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold_id(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Família de ícones preenchidos, usada em estados ativos. O traço comum sai da
/// própria fonte de texto, que tem o Phosphor regular como reserva.
pub fn fill_family() -> FontFamily {
    FontFamily::Name("phosphor-fill".into())
}

/// Texto em negrito na cor principal.
pub fn title(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(bold_id(size)).color(text())
}

/// Segoe UI no Windows (a fonte do sistema, com peso de verdade para títulos),
/// Ubuntu embutida nos demais. Os ícones Phosphor entram como reserva, então
/// `"⟨ícone⟩  Texto"` funciona em qualquer rótulo. Outros alfabetos vêm do
/// provedor de fontes do sistema (feature `system_fonts` do eframe).
pub fn install_fonts(ctx: &egui::Context) {
    set_fonts(ctx, None);
}

const DISPLAY: &str = "fonte-do-tema";

/// Cenário cuja fonte de título está em uso.
fn display_skin(ctx: &egui::Context) -> Option<Skin> {
    ctx.data(|d| d.get_temp::<Option<Skin>>(egui::Id::unique(DISPLAY))).flatten()
}

/// Troca a fonte dos títulos e botões conforme o cenário; relê os arquivos
/// apenas quando isso muda.
pub fn use_display_font(ctx: &egui::Context, skin: Option<Skin>) {
    if display_skin(ctx) == skin {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(DISPLAY), skin));
    // Cyberpunk e Pathologic pedem cantos quase retos.
    SHARP.store(matches!(skin, Some(Skin::NightCity | Skin::SandPlague)), Ordering::Relaxed);
    set_fonts(ctx, skin);
}

/// A fonte que a pessoa colocou na pasta do tema ou, sem ela, uma do Windows:
/// Impact no Persona 5, Palatino no Final Fantasy VII, Segoe Black itálica no Persona 3,
/// Trebuchet no Persona 4, Rajdhani (embutida) no Cyberpunk 2077, Georgia no Pathologic 3.
fn display_font(skin: Skin) -> Option<Vec<u8>> {
    let is_font = |b: &Vec<u8>| [&[0, 1, 0, 0][..], b"OTTO", b"true", b"ttcf"].iter().any(|m| b.starts_with(m));
    let own = [skin.user_file("ttf"), skin.user_file("otf")];
    let system = match skin {
        Skin::Reactor => "palab.ttf",
        Skin::BlueHour => "seguibli.ttf",
        Skin::YellowFog => "trebucbd.ttf",
        Skin::RedHeist => "impact.ttf",
        // Vem com o app: é a fonte da interface do jogo e não é do Windows.
        Skin::NightCity => {
            let user = own.into_iter().filter_map(|path| std::fs::read(path).ok()).find(is_font);
            return user.or_else(|| Some(RAJDHANI_BOLD.to_vec()));
        }
        Skin::SandPlague => "georgiab.ttf",
    };
    own.into_iter()
        .chain([format!("C:/Windows/Fonts/{system}").into()])
        .filter_map(|path| std::fs::read(path).ok())
        // O egui encerra o app com um arquivo que não é fonte.
        .find(is_font)
}

fn set_fonts(ctx: &egui::Context, skin: Option<Skin>) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, path: &str| -> bool {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
        true
    };
    let regular = add("segoe", "C:/Windows/Fonts/segoeui.ttf");
    let semibold = add("segoe-bold", "C:/Windows/Fonts/seguisb.ttf")
        || add("segoe-bold", "C:/Windows/Fonts/segoeuib.ttf");
    let symbols = add("segoe-symbol", "C:/Windows/Fonts/seguisym.ttf");
    let serif = skin == Some(Skin::SandPlague) && add("georgia", "C:/Windows/Fonts/georgia.ttf");

    if regular {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    // No Cyberpunk a tipografia do jogo vale para o app inteiro, não só títulos.
    if skin == Some(Skin::NightCity) {
        let data = egui::FontData::from_static(RAJDHANI_MEDIUM).tweak(rajdhani_tweak());
        fonts.font_data.insert("rajdhani".into(), Arc::new(data));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "rajdhani".into());
    }
    // No Pathologic o app inteiro é serifado, como um livro antigo.
    if serif {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "georgia".into());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    if symbols {
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("segoe-symbol".into());
        }
    }

    let mut bold_stack = fonts.families[&FontFamily::Proportional].clone();
    if semibold && skin != Some(Skin::NightCity) && !serif {
        bold_stack.insert(0, "segoe-bold".into());
    }
    if let Some(bytes) = skin.and_then(display_font) {
        let mut data = egui::FontData::from_owned(bytes);
        // A Palatino assenta alto na linha; sem isto o rótulo dos botões sobe.
        if skin == Some(Skin::Reactor) {
            data.tweak.y_offset_factor = 0.18;
        }
        if skin == Some(Skin::NightCity) {
            data.tweak = rajdhani_tweak();
        }
        fonts.font_data.insert(DISPLAY.into(), Arc::new(data));
        bold_stack.insert(0, DISPLAY.into());
    }
    fonts.families.insert(bold(), bold_stack);

    fonts.font_data.insert(
        "phosphor-fill".into(),
        Arc::new(egui_phosphor::Variant::Fill.font_data()),
    );
    fonts.families.insert(fill_family(), vec!["phosphor-fill".into()]);
    ctx.set_fonts(fonts);
}

const RAJDHANI_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/rajdhani/Rajdhani-Medium.ttf");
const RAJDHANI_BOLD: &[u8] = include_bytes!("../../assets/fonts/rajdhani/Rajdhani-Bold.ttf");

/// A Rajdhani é miúda para o mesmo corpo da Segoe.
fn rajdhani_tweak() -> egui::FontTweak {
    egui::FontTweak { scale: 1.12, ..Default::default() }
}

/// Ligado pelo tema que pede cantos quase retos.
static SHARP: AtomicBool = AtomicBool::new(false);

/// Os três cantos do app. Dentro de um cartão `LG` com folga de 8, o canto é `SM`.
pub mod radius {
    pub const SM: u8 = 8;
    pub const MD: u8 = 12;
    pub const LG: u8 = 16;
}

pub fn card_rounding() -> u8 {
    if SHARP.load(Ordering::Relaxed) { 2 } else { radius::LG }
}

pub fn widget_rounding() -> u8 {
    if SHARP.load(Ordering::Relaxed) { 1 } else { radius::SM }
}

pub fn apply(ctx: &egui::Context) {
    let k = colors();
    let mut style = (*ctx.global_style()).clone();
    let v = &mut style.visuals;

    v.dark_mode = k.dark;
    v.override_text_color = Some(k.text);
    v.weak_text_color = Some(k.muted);
    v.hyperlink_color = k.accent_text;
    v.warn_fg_color = k.accent_text;
    v.error_fg_color = k.danger;

    v.selection.bg_fill = palettes::mix(k.card, k.accent, 0.45);
    v.selection.stroke = Stroke::new(1.0_f32, k.accent_text);

    v.window_fill = k.card;
    v.window_stroke = Stroke::new(1.0_f32, k.border);
    v.window_corner_radius = CornerRadius::same(radius::LG);
    v.menu_corner_radius = CornerRadius::same(radius::MD);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if k.dark { 150 } else { 50 }),
    };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, ..v.window_shadow };

    v.panel_fill = k.bg;
    v.faint_bg_color = k.card;
    v.extreme_bg_color = k.input;
    v.text_edit_bg_color = Some(k.input);
    v.slider_trailing_fill = true;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);

    let paint = |s: &mut egui::style::WidgetVisuals, bg: Color32, line: Color32, fg: Color32| {
        s.bg_fill = bg;
        s.weak_bg_fill = bg;
        s.bg_stroke = Stroke::new(1.0_f32, line);
        s.fg_stroke = Stroke::new(1.0_f32, fg);
        s.corner_radius = CornerRadius::same(widget_rounding());
        s.expansion = 0.0;
    };
    let w = &mut v.widgets;
    paint(&mut w.noninteractive, k.card, k.border, k.muted);
    paint(&mut w.inactive, k.input, k.border, k.text);
    // O egui pinta o trilho do slider com `bg_fill`; botões usam `weak_bg_fill`.
    w.inactive.bg_fill = palettes::mix(k.card, k.muted, 0.35);
    paint(&mut w.hovered, k.hover, palettes::mix(k.border, k.accent, 0.55), k.text);
    paint(&mut w.active, k.accent_soft, k.accent, k.text);
    paint(&mut w.open, k.hover, k.border, k.text);

    let s = &mut style.spacing;
    s.scroll = egui::style::ScrollStyle::floating();
    // O esmaecido do egui pinta com a cor de fundo, que aqui pode ser uma capa.
    s.scroll.fade.strength = 0.0;
    if is_compact() {
        s.item_spacing = egui::vec2(7.0, 6.0);
        s.button_padding = egui::vec2(10.0, 5.0);
        s.window_margin = egui::Margin::same(12);
    } else {
        s.item_spacing = egui::vec2(10.0, 10.0);
        s.button_padding = egui::vec2(14.0, 8.0);
        s.window_margin = egui::Margin::same(18);
    }

    // O egui guarda um estilo por tema (claro/escuro) e alterna conforme o
    // sistema. Quem decide aqui é a nossa paleta, então os dois ficam iguais.
    ctx.all_styles_mut(|st| *st = style.clone());
}

/// Margem interna do `card_frame`. Exposta para quem precisa converter entre a
/// altura externa de um cartão e a altura do conteúdo dentro dele.
pub const CARD_MARGIN: f32 = 18.0;

/// Largura de conteúdo abaixo da qual a página entra em modo estreito. É o que
/// sobra com a janela no tamanho mínimo (700px), descontando a barra lateral e
/// as margens do painel central.
pub const NARROW_W: f32 = 470.0;

pub fn is_narrow(ui: &egui::Ui) -> bool {
    ui.available_width() < NARROW_W
}

/// Cabeçalho padrão de aba: título + subtítulo.
///
/// Os dois quebram linha e o título encolhe em janela estreita. Um `ui.label`
/// solto dentro de `horizontal` não quebra, e no tamanho mínimo de janela o
/// título simplesmente saía pela borda direita e era cortado.
pub fn page_header(ui: &mut egui::Ui, heading: &str, subtitle: &str) {
    let size = if is_narrow(ui) { 22.0 } else { 30.0 };
    let drawn = match display_skin(ui.ctx()) {
        Some(Skin::RedHeist) => skins::cutout_heading(ui, heading, size, &colors()),
        Some(Skin::Reactor) => skins::serif_heading(ui, heading, size, &colors()),
        Some(Skin::SandPlague) => skins::clock_heading(ui, heading, size, &colors()),
        Some(Skin::NightCity) => skins::glitch_heading(ui, heading, size, &colors()),
        Some(Skin::BlueHour) => skins::slant_heading(ui, heading, size, &colors()),
        Some(Skin::YellowFog) => skins::banner_heading(ui, heading, size, &colors()),
        _ => false,
    };
    if !drawn {
        ui.add(egui::Label::new(title(heading, size)).wrap());
    }
    if !subtitle.is_empty() {
        ui.add_space(-4.0);
        ui.add(egui::Label::new(RichText::new(subtitle).color(text_muted()).size(14.0)).wrap());
    }
}

/// Janela de diálogo, com respiro em volta. A margem de fábrica é a dos menus,
/// apertada demais para texto; em janela baixa ela encolhe para tudo caber.
pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let margin = if ctx.content_rect().height() < 600.0 { 16 } else { 26 };
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(margin));
    egui::Modal::new(id).frame(frame)
}

/// Contorno do cartão só onde a cor dele não basta para separá-lo do fundo (alto
/// contraste e temas quase planos). O traço invisível mantém o tamanho.
fn card_line() -> Color32 {
    if palettes::contrast(bg_app(), bg_card()) < 1.08 { border() } else { Color32::TRANSPARENT }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(bg_card())
        .corner_radius(CornerRadius::same(card_rounding()))
        .stroke(Stroke::new(1.0_f32, card_line()))
        .inner_margin(egui::Margin::same(CARD_MARGIN as i8))
}

/// Cartão que é um botão inteiro: clica-se em qualquer ponto dele.
pub fn click_card(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let mut card = card_frame().begin(ui);
    add(&mut card.content_ui);
    let resp = card.allocate_space(ui).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() || resp.has_focus() {
        card.frame = card.frame.fill(bg_card_hover());
    }
    card.paint(ui);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp
}

/// Linha de lista clicável de ponta a ponta: ícone, texto e um detalhe à direita.
pub fn list_row(ui: &mut egui::Ui, icon: &str, label: &str, detail: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let on = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(widget_rounding()), bg_card_hover());
    }
    let cy = rect.center().y;
    let color = if on { accent_text() } else { text_muted() };
    paint_icon(p, egui::pos2(rect.min.x + 18.0, cy), icon, FontId::proportional(16.0), color);
    let right = p.layout_no_wrap(detail.to_owned(), FontId::proportional(12.0), text_muted());
    let end = rect.max.x - 10.0 - right.size().x;
    p.galley(egui::pos2(end, cy - right.size().y / 2.0), right, text_muted());
    let x = rect.min.x + 38.0;
    let name = elided(p, label, FontId::proportional(14.0), text(), end - 12.0 - x);
    p.galley(egui::pos2(x, cy - name.size().y / 2.0), name, text());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn accent_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).font(bold_id(14.0)).color(on_accent()))
        .fill(accent())
        // Contorno da cor do fundo: sem ele o botão sai 2 px mais baixo que o vizinho.
        .stroke(Stroke::new(1.0_f32, accent()))
        .corner_radius(CornerRadius::same(widget_rounding()))
}

pub fn ghost_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).color(text()).size(14.0))
        .fill(bg_card_hover())
        .stroke(Stroke::new(1.0_f32, bg_card_hover()))
        .corner_radius(CornerRadius::same(widget_rounding()))
}

/// Fundo do que está escolhido. Neutro: a cor de destaque fica para a ação principal.
pub fn bg_selected() -> Color32 {
    palettes::mix(bg_card(), text(), 0.20)
}

/// Botão de opção (idioma, formato, filtro): preenchido quando escolhido.
pub fn choice(label: impl Into<String>, selected: bool) -> egui::Button<'static> {
    let (fill, fg, line) = if selected {
        (bg_selected(), text(), if card_line() == Color32::TRANSPARENT { bg_selected() } else { text_muted() })
    } else {
        (bg_input(), text_muted(), border())
    };
    egui::Button::new(RichText::new(label).color(fg).size(14.0))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, line))
        .corner_radius(CornerRadius::same(widget_rounding()))
}

/// Contorno de controles pequenos. A borda dos cartões é discreta demais para
/// eles: numa caixa vazia ou no trilho, a linha é tudo o que há para ver.
fn control_line() -> Color32 {
    palettes::mix(bg_card(), text_muted(), 0.65)
}

/// Caixa de seleção: contorno nítido quando vazia, cor de destaque quando marcada.
pub fn check(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    const BOX: f32 = 18.0;
    let gap = if label.is_empty() { 0.0 } else { 10.0 };
    let wrap = (ui.available_width() - BOX - gap).max(40.0);
    let galley = ui.painter().layout(label.to_owned(), egui::FontId::proportional(14.0), text(), wrap);
    let size = egui::vec2(BOX + gap + galley.size().x, galley.size().y.max(24.0));
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let at = egui::Rect::from_center_size(
        egui::pos2(rect.left() + BOX / 2.0, rect.center().y),
        egui::Vec2::splat(BOX),
    );
    let line = if *on || resp.hovered() || resp.has_focus() { accent() } else { control_line() };
    let fill = if *on { accent() } else { bg_input() };
    let p = ui.painter();
    p.rect(at, CornerRadius::same(5), fill, Stroke::new(1.5_f32, line), egui::StrokeKind::Inside);
    if *on {
        let font = egui::FontId::proportional(13.0);
        paint_icon(p, at.center(), egui_phosphor::regular::CHECK, font, on_accent());
    }
    if resp.has_focus() {
        p.rect_stroke(at.expand(3.0), CornerRadius::same(7), Stroke::new(1.5_f32, text()), egui::StrokeKind::Inside);
    }
    let y = rect.center().y - galley.size().y / 2.0;
    p.galley(egui::pos2(at.right() + gap, y), galley, text());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *on, label));
    resp
}

/// Seletor de cor com contorno: sem ele, a cor igual à do cartão some.
pub fn color_button(ui: &mut egui::Ui, color: &mut Color32) -> egui::Response {
    let r = egui::color_picker::color_edit_button_srgba(ui, color, egui::color_picker::Alpha::Opaque);
    let round = CornerRadius::same(widget_rounding());
    ui.painter().rect_stroke(r.rect, round, Stroke::new(1.0_f32, control_line()), egui::StrokeKind::Outside);
    r
}

/// Rótulo pequeno que abre uma seção dentro de um cartão.
pub fn section_label(ui: &mut egui::Ui, s: &str) {
    ui.label(RichText::new(s).font(bold_id(12.0)).color(text_muted()));
}

/// Espaços do app, em passos de 4. Margem ou vão novo sai daqui, não de um número solto.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 16.0;
    pub const LG: f32 = 20.0;
    pub const XL: f32 = 36.0;
}

/// Folga entre o desenho do ícone e a beira do `icon_button`, de cada lado.
pub const ICON_PAD: f32 = 7.0;

/// Pinta um ícone com o desenho no centro de `center`. `Painter::text` centraliza a
/// linha de texto, e as fontes de ícone comum e preenchido têm linhas de alturas
/// diferentes: o mesmo ícone descia ao ficar ativo. Na horizontal vale a largura da
/// letra, que já é a grade em que os ícones foram desenhados.
pub fn paint_icon(painter: &egui::Painter, center: egui::Pos2, icon: &str, font: FontId, color: Color32) {
    let galley = painter.layout_no_wrap(icon.to_owned(), font, color);
    let at = egui::pos2(center.x - galley.size().x / 2.0, center.y - galley.mesh_bounds.center().y);
    painter.galley(at, galley, color);
}

/// Botão redondo só com ícone. `active` usa o ícone preenchido, em destaque.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    active: bool,
    tip: &str,
) -> egui::Response {
    let side = size + ICON_PAD * 2.0;
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    let on = resp.hovered() || resp.has_focus();
    if on && ui.is_enabled() {
        ui.painter().circle_filled(rect.center(), side / 2.0, bg_card_hover());
    }
    let color = match (ui.is_enabled(), active, on) {
        (false, ..) => text_faint().gamma_multiply(0.5),
        (_, true, _) => accent_text(),
        (_, _, true) => text(),
        _ => text_muted(),
    };
    let family = if active { fill_family() } else { FontFamily::Proportional };
    let font = FontId::new(size, family);
    paint_icon(ui.painter(), rect.center(), icon, font, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

/// Uma linha de texto cortada com reticências para caber em `max_w`.
pub fn elided(
    painter: &egui::Painter,
    s: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(s.replace('\n', " "), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(0.0));
    painter.layout_job(job)
}

pub fn paste_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

pub fn set_clipboard(text: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text.to_string()))
        .is_ok()
}

pub const NAV_H: f32 = 36.0;

pub fn nav_item(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool) -> egui::Response {
    let h = if is_compact() { NAV_H - 5.0 } else { NAV_H };
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click());
    let on = resp.hovered() || resp.has_focus();
    let bg = match (selected, on) {
        (true, _) => bg_selected(),
        (_, true) => bg_card_hover(),
        _ => Color32::TRANSPARENT,
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(widget_rounding()), bg);

    let fg = if selected || on { text() } else { text_muted() };
    let family = if selected { fill_family() } else { FontFamily::Proportional };
    paint_icon(&painter, egui::pos2(rect.min.x + 20.0, rect.center().y), icon, FontId::new(18.0, family), fg);
    // O peso não muda ao escolher: o texto mudaria de largura.
    let galley = elided(&painter, label, FontId::proportional(14.0), fg, rect.width() - 48.0);
    let y = rect.center().y - galley.size().y / 2.0;
    painter.galley(egui::pos2(rect.min.x + 40.0, y), galley, fg);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    // Teste único: a paleta ativa é estado global e os testes rodam em paralelo.
    #[test]
    fn activating_a_palette_swaps_every_colour_and_the_egui_style() {
        let ctx = egui::Context::default();
        let dark = Colors::from_seed(&palettes::by_id("nord").unwrap().seed, None, false);
        activate(&ctx, dark);
        assert!(colors().dark);
        assert_eq!((bg_app(), accent()), (dark.bg, dark.accent));
        assert_eq!(ctx.global_style().visuals.panel_fill, dark.bg);

        let pink = Color32::from_rgb(0xec, 0x48, 0x99);
        let seed = palettes::by_id("ocean-light").unwrap().seed;
        activate(&ctx, Colors::from_seed(&seed, Some(pink), false));
        assert!(!colors().dark);
        assert_eq!(accent(), pink, "o destaque escolhido vale sobre o do tema");
        assert!(!ctx.global_style().visuals.dark_mode);
    }
}
