//! O que se faz com uma letra: traduzir e tirar um trecho como imagem.

use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::library::Track;
use crate::ui::i18n::Lang;
use crate::ui::library_tab::dialog;
use crate::ui::shot::{self, Shot, Took};
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::{palettes, theme};

const CARD: Vec2 = vec2(480.0, 600.0);
/// Mais que isto não cabe com letra legível.
const MAX_LINES: usize = 6;

#[derive(Default)]
pub struct LyricsUi {
    pub translate: Option<(i64, String)>,
    pub card: Option<Card>,
}

pub struct Card {
    track: Track,
    lines: Vec<String>,
    /// Trecho escolhido: do primeiro ao último verso.
    from: usize,
    to: usize,
    shot: Option<Shot>,
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

pub fn open_translation(app: &mut App) {
    if let Some(id) = app.music.queue.current {
        app.lib.lyrics.translate = Some((id, app.music.lib.stored_lyrics(id).translation));
    }
}

/// Abre o cartão no verso cantado agora.
pub fn open_card(app: &mut App, at: Option<usize>) {
    let (Some(t), Some(all)) = (app.music.current().cloned(), app.music.lyrics()) else { return };
    let lines: Vec<String> = all.iter().map(|l| l.text.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if lines.is_empty() {
        return;
    }
    // O índice conta também as linhas em branco.
    let from = at.map_or(0, |at| all[..at.min(all.len())].iter().filter(|l| !l.text.trim().is_empty()).count()).min(lines.len() - 1);
    let to = (from + 1).min(lines.len() - 1);
    app.lib.lyrics.card = Some(Card { track: t, lines, from, to, shot: None });
}

pub fn render_dialogs(app: &mut App, ctx: &egui::Context) {
    translation(app, ctx);
    card(app, ctx);
}

fn translation(app: &mut App, ctx: &egui::Context) {
    let Some((id, mut text)) = app.lib.lyrics.translate.take() else { return };
    let p = pt(app);
    let (out, close) = dialog(ctx, "traducao", 520.0, |ui| {
        ui.label(theme::title(tr(p, "Tradução da letra", "Lyrics translation"), 19.0));
        let hint = tr(p, "Cole aqui, um verso por linha, na mesma ordem. Cada um aparece embaixo do original.", "Paste it here, one line per verse, in the same order. Each shows below the original.");
        ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
        let height = (ctx.content_rect().height() - 260.0).clamp(90.0, 340.0);
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut text).desired_rows(8).desired_width(f32::INFINITY).margin(vec2(12.0, 10.0)));
        });
        ui.add_space(6.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add(theme::accent_button(tr(p, "Salvar", "Save"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match out.or(close.then_some(false)) {
        Some(true) => {
            app.music.lib.set_translation(id, &text);
            app.music.forget_lyrics();
        }
        Some(false) => {}
        None => app.lib.lyrics.translate = Some((id, text)),
    }
}

fn card(app: &mut App, ctx: &egui::Context) {
    let Some(mut c) = app.lib.lyrics.card.take() else { return };
    let p = pt(app);
    if let Some(mut s) = c.shot.take() {
        match s.frame(ctx, CARD, |ui, rect| paint(app, ui, rect, &c)) {
            Took::Waiting => c.shot = Some(s),
            took => shot::finish(app, took, "volumen-letra.png", p),
        }
        app.lib.lyrics.card = Some(c);
        return;
    }
    let (out, close) = dialog(ctx, "cartao-letra", 720.0, |ui| {
        ui.label(theme::title(tr(p, "Cartão da letra", "Lyrics card"), 19.0));
        let hint = tr(p, "Clique no primeiro e no último verso do trecho.", "Click the first and the last line of the excerpt.");
        ui.label(RichText::new(hint).color(theme::text_muted()));
        let height = (ctx.content_rect().height() - 210.0).clamp(150.0, 420.0);
        ui.horizontal_top(|ui| {
            let side = height * CARD.x / CARD.y;
            let list = ui.available_width() - side - 18.0;
            ui.allocate_ui_with_layout(vec2(list, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list);
                egui::ScrollArea::vertical().id_salt("versos").auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for i in 0..c.lines.len() {
                        let on = (c.from..=c.to).contains(&i);
                        let color = if on { theme::accent_text() } else { theme::text() };
                        let b = egui::Button::new(RichText::new(&c.lines[i]).color(color)).frame(on).wrap();
                        if ui.add(b).clicked() {
                            (c.from, c.to) = choose((c.from, c.to), i);
                        }
                    }
                });
            });
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(side, height), egui::Sense::hover());
            paint(app, ui, rect, &c);
        });
        ui.add_space(6.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add(theme::accent_button(&format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr(p, "Salvar imagem", "Save image")))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match out.or(close.then_some(false)) {
        Some(false) => return,
        Some(true) => c.shot = Some(Shot::new()),
        None => {}
    }
    app.lib.lyrics.card = Some(c);
}

/// Um clique começa o trecho; o seguinte, mais abaixo, termina nele.
fn choose((from, to): (usize, usize), i: usize) -> (usize, usize) {
    if from == to && i > from { (from, i.min(from + MAX_LINES - 1)) } else { (i, i) }
}

fn paint(app: &mut App, ui: &mut Ui, rect: Rect, c: &Card) {
    let s = rect.width() / CARD.x;
    let cover = CoverRef::track(&c.track);
    // A cor da capa, escurecida até o branco ler bem em cima.
    let tint = app.music.covers.get(&crate::music::art(&c.track)).and_then(|x| x.accent).unwrap_or(cover.colors.0);
    let (top, bottom) = (palettes::mix(tint, Color32::BLACK, 0.55), palettes::mix(tint, Color32::BLACK, 0.8));
    let mut m = egui::Mesh::default();
    for (at, color) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
        m.colored_vertex(at, color);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(m);
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let art = Rect::from_min_size(at(36.0, 36.0), Vec2::splat(64.0 * s));
    widgets::paint_cover(ui, &mut app.music.covers, art, (8.0 * s) as u8, &cover);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let soft = Color32::from_white_alpha(190);
    let line = |y: f32, text: &str, font: FontId, color| {
        let g = theme::elided(&painter, text, font, color, 330.0 * s);
        painter.galley(at(114.0, y), g, color);
    };
    line(44.0, &c.track.title, theme::bold_id(19.0 * s), Color32::WHITE);
    line(70.0, &c.track.artist, FontId::proportional(15.0 * s), soft);
    let text = c.lines[c.from..=c.to].join("\n");
    let area = Rect::from_min_max(at(36.0, 130.0), at(444.0, 540.0));
    // O maior corpo em que o trecho cabe.
    let mut size = 38.0;
    let galley = loop {
        let g = painter.layout(text.clone(), theme::bold_id(size * s), Color32::WHITE, area.width());
        if g.size().y <= area.height() || size <= 14.0 {
            break g;
        }
        size -= 2.0;
    };
    painter.galley(pos2(area.left(), area.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    painter.rect_filled(Rect::from_min_size(at(36.0, 556.0), vec2(20.0, 3.0) * s), CornerRadius::ZERO, soft);
    painter.text(at(444.0, 557.0), Align2::RIGHT_CENTER, brand!(), theme::bold_id(14.0 * s), soft);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_clicks_choose_the_excerpt() {
        assert_eq!(choose((2, 5), 7), (7, 7), "recomeça");
        assert_eq!(choose((7, 7), 9), (7, 9));
        assert_eq!(choose((7, 7), 40), (7, 12), "até seis versos");
        assert_eq!(choose((7, 7), 3), (3, 3));
    }
}
