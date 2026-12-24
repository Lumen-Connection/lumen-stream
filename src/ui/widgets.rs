//! Peças visuais compartilhadas pelas telas de música: capas, cartões, barras.

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, TextureId, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::music::covers::{Art, Covers};
use crate::music::library::{Playlist, Track};
use crate::ui::skins::{self, Skin};
use crate::ui::{palettes, theme};

/// Texto no idioma da interface.
pub fn tr(pt: bool, a: &'static str, b: &'static str) -> &'static str {
    if pt { a } else { b }
}

/// Rótulo ao lado de campo ou botão, no meio da altura deles. A linha que quebra
/// alinha tudo pelo topo, e o texto ficaria mais alto que o vizinho.
pub fn row_label(ui: &mut Ui, text: impl Into<egui::RichText>) -> egui::Response {
    let label = egui::WidgetText::from(text.into());
    let width = label.clone().into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 34.0), layout, |ui| ui.add(egui::Label::new(label).extend())).inner
}

/// Data do banco ("2026-12-21 22:49:26") como se lê: sem segundos e, em português,
/// com o dia na frente.
pub fn when(created_at: &str, pt: bool) -> String {
    let format = if pt { "%d/%m/%Y %H:%M" } else { "%Y-%m-%d %H:%M" };
    chrono::NaiveDateTime::parse_from_str(created_at, "%Y-%m-%d %H:%M:%S")
        .map_or_else(|_| created_at.to_string(), |d| d.format(format).to_string())
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// "12 músicas · 48 min"
pub fn summary(pt: bool, count: usize, ms: i64) -> String {
    let noun = match (pt, count) {
        (true, 1) => "música",
        (true, _) => "músicas",
        (false, 1) => "song",
        (false, _) => "songs",
    };
    let min = (ms.max(0) / 60_000) as u64;
    match (count, min) {
        (0, _) => format!("0 {noun}"),
        (n, 0) => format!("{n} {noun}"),
        (n, m) if m < 60 => format!("{n} {noun} · {m} min"),
        (n, m) => format!("{n} {noun} · {} h {:02} min", m / 60, m % 60),
    }
}

/// "Título — Artista", ou só o título.
pub fn track_line(t: &Track) -> String {
    if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.title, t.artist) }
}

pub fn artist_label(t: &Track, pt: bool) -> &str {
    if t.artist.is_empty() { tr(pt, "Artista desconhecido", "Unknown artist") } else { &t.artist }
}

/// O que desenhar no lugar da capa, com o degradê de reserva.
#[derive(Clone)]
pub struct CoverRef {
    pub art: Option<Art>,
    pub colors: (Color32, Color32),
    pub icon: &'static str,
    /// Redonda: é gente, não disco.
    pub round: bool,
}

impl CoverRef {
    pub fn track(t: &Track) -> Self {
        CoverRef {
            art: (!t.missing).then(|| crate::music::art(t)),
            colors: pair(&t.color1, &t.color2),
            icon: ic::MUSIC_NOTE,
            round: false,
        }
    }

    /// Foto escolhida ou, sem ela, a capa de uma música do artista.
    pub fn artist(image: Option<&String>, first: Option<&Track>) -> Self {
        let colors = first.map(|t| pair(&t.color1, &t.color2)).unwrap_or_else(|| pair("", ""));
        let art = image.map(|i| Art::Image(i.clone())).or_else(|| first.filter(|t| !t.missing).map(crate::music::art));
        CoverRef { art, colors, icon: ic::MICROPHONE_STAGE, round: true }
    }

    /// Capa escolhida pelo usuário ou, sem ela, a da primeira música.
    pub fn playlist(p: &Playlist, first: Option<&Track>) -> Self {
        let art = if !p.cover_image.is_empty() {
            Some(Art::Image(p.cover_image.clone()))
        } else {
            first.map(crate::music::art)
        };
        CoverRef { art, colors: pair(&p.color1, &p.color2), icon: ic::PLAYLIST, round: false }
    }

    pub fn liked() -> Self {
        let a = theme::accent();
        CoverRef { art: None, colors: (a, palettes::mix(a, Color32::BLACK, 0.45)), icon: ic::HEART, round: false }
    }
}

fn pair(a: &str, b: &str) -> (Color32, Color32) {
    let or = |s: &str, d| palettes::from_hex(s).unwrap_or(d);
    (or(a, Color32::from_rgb(0xe8, 0xa4, 0x4a)), or(b, Color32::from_rgb(0xd4, 0x5d, 0x5d)))
}

const FULL_UV: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

pub fn paint_texture(painter: &egui::Painter, rect: Rect, rounding: u8, tex: TextureId, tint: Color32) {
    painter.add(
        egui::epaint::RectShape::filled(rect, CornerRadius::same(rounding), tint)
            .with_texture(tex, FULL_UV),
    );
}

/// Imagem já na memória, quadrada pelo centro como as capas são mostradas.
pub fn square_texture(ctx: &egui::Context, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?;
    let side = img.width().min(img.height());
    let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side).to_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied([side as usize; 2], &img);
    Some(ctx.load_texture("capa nova", color, egui::TextureOptions::LINEAR))
}

/// Degradê em diagonal, de `a` (canto de cima) a `b`. Os texels da textura 2×2 têm o
/// centro em 0,25 e 0,75: usar a borda toda deixaria faixas de cor chapada.
pub fn paint_gradient(ui: &Ui, covers: &mut Covers, rect: Rect, rounding: u8, colors: (Color32, Color32)) {
    let tex = covers.gradient(ui.ctx(), colors);
    let uv = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
    let shape = egui::epaint::RectShape::filled(rect, CornerRadius::same(rounding), Color32::WHITE);
    ui.painter().add(shape.with_texture(tex, uv));
}

pub fn paint_cover(ui: &Ui, covers: &mut Covers, rect: Rect, rounding: u8, c: &CoverRef) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let rounding = if c.round { (rect.height() / 2.0).min(255.0) as u8 } else { rounding };
    if let Some(cover) = c.art.as_ref().and_then(|a| covers.get(a)) {
        return paint_texture(ui.painter(), rect, rounding, cover.tex.id(), Color32::WHITE);
    }
    paint_gradient(ui, covers, rect, rounding, c.colors);
    theme::paint_icon(
        ui.painter(),
        rect.center(),
        c.icon,
        FontId::new(rect.height() * 0.4, theme::fill_family()),
        Color32::from_white_alpha(225),
    );
}

/// Capa em disco, opcionalmente girada: usada no modo vinil.
pub fn paint_disc(painter: &egui::Painter, center: Pos2, radius: f32, tex: TextureId, angle: f32) {
    const N: u32 = 72;
    let mut mesh = egui::Mesh::with_texture(tex);
    let vertex = |pos, uv| egui::epaint::Vertex { pos, uv, color: Color32::WHITE };
    mesh.vertices.push(vertex(center, pos2(0.5, 0.5)));
    for i in 0..=N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let uv = pos2(0.5 + a.cos() * 0.5, 0.5 + a.sin() * 0.5);
        let dir = vec2((a + angle).cos(), (a + angle).sin());
        mesh.vertices.push(vertex(center + dir * radius, uv));
    }
    for i in 1..=N {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Barras que pulam ao lado da música tocando; paradas quando pausada.
pub fn equalizer(ui: &Ui, center: Pos2, color: Color32, playing: bool) {
    let t = if playing { ui.input(|i| i.time) as f32 } else { 0.0 };
    for (i, speed) in [5.1f32, 7.3, 6.1].iter().enumerate() {
        let h = if playing { 5.0 + 4.0 * ((t * speed + i as f32).sin() + 1.0) } else { 4.0 };
        let x = center.x + (i as f32 - 1.0) * 5.0;
        let bar = Rect::from_min_max(pos2(x - 1.5, center.y + 7.0 - h), pos2(x + 1.5, center.y + 7.0));
        ui.painter().rect_filled(bar, 1.0, color);
    }
    if playing {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// Botão redondo preenchido de tocar/pausar.
pub fn play_button(ui: &mut Ui, side: f32, playing: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    paint_play(ui, rect, playing, resp.hovered() || resp.has_focus());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    resp.on_hover_text(tip)
}

fn paint_play(ui: &Ui, rect: Rect, playing: bool, hot: bool) {
    let grow = if hot { 1.5 } else { 0.0 };
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0 + grow, theme::accent());
    theme::paint_icon(
        ui.painter(),
        rect.center(),
        if playing { ic::PAUSE } else { ic::PLAY },
        FontId::new(rect.width() * 0.46, theme::fill_family()),
        theme::on_accent(),
    );
}

#[derive(Default)]
pub struct CardClick {
    pub open: bool,
    pub play: bool,
    pub response: Option<egui::Response>,
}

/// Cartão de prateleira: capa quadrada, título e subtítulo, com o botão de tocar
/// aparecendo ao passar o mouse.
pub fn cover_card(
    ui: &mut Ui,
    covers: &mut Covers,
    width: f32,
    cover: &CoverRef,
    heading: &str,
    sub: &str,
) -> CardClick {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, card_height(width)), Sense::click());
    let mut out = CardClick::default();
    if ui.is_rect_visible(rect) {
        let hot = resp.hovered() || resp.contains_pointer() || resp.has_focus();
        if hot {
            ui.painter().rect_filled(rect, CornerRadius::same(14), theme::bg_card_hover());
        }
        let art = Rect::from_min_size(rect.min + Vec2::splat(8.0), Vec2::splat(width - 16.0));
        paint_cover(ui, covers, art, 11, cover);
        let x = art.min.x + 2.0;
        let line = |s: &str, font, color, y: f32| {
            let g = theme::elided(ui.painter(), s, font, color, art.width() - 4.0);
            ui.painter().galley(pos2(x, y), g, color);
        };
        line(heading, theme::bold_id(14.0), theme::text(), art.max.y + 8.0);
        line(sub, FontId::proportional(12.5), theme::text_muted(), art.max.y + 28.0);
        if hot {
            let side = 40.0;
            let at = Rect::from_center_size(art.max - Vec2::splat(side / 2.0 + 8.0), Vec2::splat(side));
            let play = ui.interact(at, resp.id.with("play"), Sense::click());
            paint_play(ui, at, false, play.hovered());
            out.play = play.clicked();
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, heading));
    out.open = resp.clicked();
    out.response = Some(resp);
    out
}

pub fn card_height(width: f32) -> f32 {
    width + 40.0
}

/// Fileira de cartões com a capa alinhada ao título da página: avança sobre a
/// margem interna do cartão (8 px) dos dois lados.
pub fn card_row(ui: &mut Ui, target: f32, add: impl FnOnce(&mut Ui, usize, f32)) {
    const GAP: f32 = 10.0;
    let (cols, w) = grid_fit(ui.available_width() + 16.0, target, GAP);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), card_height(w)), Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.expand2(vec2(8.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    row.spacing_mut().item_spacing.x = GAP;
    add(&mut row, cols, w);
}

/// Quantos cartões cabem na largura, e a largura exata de cada um.
pub fn grid_fit(available: f32, target: f32, gap: f32) -> (usize, f32) {
    let n = ((available + gap) / (target + gap)).floor().max(1.0);
    (n as usize, ((available - gap * (n - 1.0)) / n).floor())
}

/// Barra fina arrastável (posição da música, volume). `value` de 0 a 1. Devolve o
/// valor durante o arraste e se o usuário acabou de soltar. Com `skin`, o cenário
/// do tema desenha o rastro, a chegada e o que anda na linha.
pub fn thin_bar(
    ui: &mut Ui,
    width: f32,
    value: f32,
    label: &str,
    skin: Option<Skin>,
) -> (Option<f32>, bool, Rect) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 16.0), Sense::click_and_drag());
    // Numa barra curta demais o viajante não cabe: fica a linha simples.
    let skin = skin.filter(|_| width >= 120.0);
    let track = rect.shrink2(vec2(if skin.is_some() { skins::INSET } else { 0.0 }, 0.0));
    let at = |p: Pos2| ((p.x - track.min.x) / track.width().max(1.0)).clamp(0.0, 1.0);
    let active = resp.is_pointer_button_down_on() || resp.dragged();
    let mut picked = None;
    if active || resp.drag_stopped() || resp.clicked() {
        picked = resp.interact_pointer_pos().map(at);
    }
    if resp.has_focus() {
        let step = ui.input(|i| {
            i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32
        });
        if step != 0.0 {
            picked = Some((value + step * 0.05).clamp(0.0, 1.0));
        }
    }
    let shown = picked.unwrap_or(value).clamp(0.0, 1.0);
    let hot = resp.hovered() || active || resp.has_focus();
    let h = if hot { 3.0 } else { 2.0 };
    let line = Rect::from_center_size(track.center(), vec2(track.width(), h * 2.0));
    let x = track.min.x + track.width() * shown;
    let p = ui.painter();
    p.rect_filled(line, h, palettes::mix(theme::bg_card(), theme::text(), 0.18));
    if let Some(skin) = skin {
        let k = theme::colors();
        let y = rect.center().y;
        skin.paint_trail(p, line.min.x, x, y, &k);
        skin.paint_goal(p, pos2(line.max.x, y), &k);
        if hot {
            p.circle_filled(pos2(x, y), 18.0, k.accent.gamma_multiply(0.22));
        }
        skin.paint_traveler(p, pos2(x, y), skins::SCALE, &k);
        if resp.has_focus() {
            skins::paint_focus(p, pos2(x, y), &k);
        }
    } else {
        p.rect_filled(Rect::from_min_max(line.min, pos2(x, line.max.y)), h, theme::accent());
        if hot {
            p.circle(pos2(x, rect.center().y), 6.5, theme::text(), Stroke::new(1.0_f32, theme::bg_card()));
        }
    }
    resp.widget_info(|| egui::WidgetInfo::slider(true, shown as f64, label));
    let keyboard = picked.is_some() && resp.has_focus() && !active;
    (picked, resp.drag_stopped() || resp.clicked() || keyboard, rect)
}

/// Estado vazio: ícone, uma frase e o que fazer.
pub fn empty_state(ui: &mut Ui, icon: &str, heading: &str, hint: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(icon).size(46.0).color(theme::text_faint()));
        ui.add_space(6.0);
        ui.label(theme::title(heading, 18.0));
        ui.add(egui::Label::new(egui::RichText::new(hint).size(14.0).color(theme::text_muted())).wrap());
    });
    ui.add_space(14.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_and_summary() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(65_999), "1:05");
        assert_eq!(clock(3_661_000), "1:01:01");
        assert_eq!(summary(true, 1, 180_000), "1 música · 3 min");
        assert_eq!(summary(false, 20, 3_900_000), "20 songs · 1 h 05 min");
        assert_eq!(summary(true, 0, 0), "0 músicas");
    }

    #[test]
    fn grid_never_overflows() {
        for w in [100.0f32, 470.0, 1080.0, 2500.0] {
            let (n, each) = grid_fit(w, 160.0, 12.0);
            assert!(n >= 1 && n as f32 * each + (n as f32 - 1.0) * 12.0 <= w, "{w}");
        }
    }
}
