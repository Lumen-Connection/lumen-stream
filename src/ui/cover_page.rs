//! A capa manda na tela: o alto das páginas de playlist, álbum e artista, e as
//! peças que ele divide com o "tocando agora".

use egui::{Color32, CornerRadius, FontId, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::ui::i18n::Lang;
use crate::ui::theme::{self, radius};
use crate::ui::titlebar;
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::library_tab;

/// Lado mínimo da imagem para ela ir de borda a borda. Abaixo disso ficaria borrada:
/// aparece como cartão, sobre o próprio desfoque.
pub const SHARP: usize = 480;

/// Do topo do conteúdo até a base do cabeçalho. Sem capa, só o que o cartão ocupa.
fn height(narrow: bool, art: bool) -> f32 {
    match (narrow, art) {
        (true, true) => 230.0,
        (true, false) => 190.0,
        (false, true) => 320.0,
        (false, false) => 256.0,
    }
}

/// De 0 a 1 entre `a` e `b`, sem quina nas pontas.
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// O trecho central de uma imagem quadrada que cobre `size` sem distorcer.
pub fn crop(size: Vec2) -> Rect {
    let (w, h) = (size.x.max(1.0), size.y.max(1.0));
    let uv = if w > h { vec2(1.0, h / w) } else { vec2(w / h, 1.0) };
    Rect::from_center_size(pos2(0.5, 0.5), uv)
}

/// Imagem com transparência que varia: `alpha` recebe a posição no retângulo, de 0 a 1.
pub fn faded(painter: &egui::Painter, rect: Rect, tex: egui::TextureId, uv: Rect, alpha: impl Fn(f32, f32) -> f32) {
    const N: u32 = 24;
    let mut mesh = egui::Mesh::with_texture(tex);
    for j in 0..=N {
        for i in 0..=N {
            let (x, y) = (i as f32 / N as f32, j as f32 / N as f32);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: rect.lerp_inside(vec2(x, y)),
                uv: uv.lerp_inside(vec2(x, y)),
                color: Color32::WHITE.gamma_multiply(alpha(x, y).clamp(0.0, 1.0)),
            });
            if i < N && j < N {
                let a = j * (N + 1) + i;
                let b = a + N + 1;
                mesh.indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Começa uma página: pinta a capa atrás do que vem e desenha o botão de voltar,
/// quando há para onde. Devolve se ele foi clicado.
pub fn open(app: &mut App, ui: &mut Ui, label: Option<&str>, cover: &CoverRef) -> bool {
    let top = ui.cursor().min.y;
    let narrow = theme::is_narrow(ui);
    let art = cover.art.as_ref().is_some_and(|a| !app.music.covers.absent(a));
    let bottom = top + height(narrow, art);
    app.lib.page_bottom = bottom;
    app.lib.page_art = cover.art.clone();
    paint(app, ui, cover, top, bottom, narrow);
    label.is_some_and(|l| library_tab::back(ui, l))
}

fn paint(app: &mut App, ui: &Ui, cover: &CoverRef, top: f32, bottom: f32, narrow: bool) {
    let clip = ui.clip_rect();
    let content = ui.max_rect();
    // A faixa sobe por trás da barra da janela, menos quando há um aviso entre as duas.
    let under_bar = !titlebar::is_fullscreen(ui.ctx()) && clip.min.y <= titlebar::HEIGHT + 4.0;
    let lift = if under_bar { titlebar::HEIGHT } else { 0.0 };
    let band = Rect::from_min_max(pos2(clip.min.x, top - 26.0 - lift), pos2(clip.max.x, bottom));
    let seen = Rect::from_min_max(pos2(clip.min.x, clip.min.y - lift), clip.max);
    if !seen.intersects(band) {
        return;
    }
    // `with_clip_rect` só encolhe, e a faixa precisa passar do alto da rolagem.
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(seen);
    let plain = app.config.high_contrast;
    let big = cover.art.as_ref().filter(|_| !plain).and_then(|a| app.music.covers.big(a));
    if let Some(b) = &big {
        // Nos temas com cenário, o fundo é o deles.
        if app.skin().is_none() {
            faded(&painter, band, b.blur.id(), crop(band.size()), |_, y| 0.5 * (1.0 - smooth(0.35, 1.0, y)));
        }
        if !cover.round && b.art.resolution()[0] >= SHARP {
            let side = band.height().min(band.width());
            let at = Rect::from_min_size(pos2(band.max.x - side, band.min.y), Vec2::splat(side));
            let strength = if narrow { 0.55 } else { 1.0 };
            faded(&painter, at, b.art.id(), widgets::FULL_UV, |x, y| {
                strength * smooth(if narrow { 0.25 } else { 0.0 }, if narrow { 1.0 } else { 0.6 }, x) * (1.0 - smooth(0.55, 1.0, y))
            });
            veil(&painter, band);
            return;
        }
        veil(&painter, band);
    }
    let side = if narrow { 96.0 } else { 208.0 };
    let at = Rect::from_min_size(pos2(content.max.x - side, bottom - side - 8.0), Vec2::splat(side));
    match &big {
        Some(b) if !cover.round => widgets::paint_texture(ui.painter(), at, radius::LG, b.art.id(), Color32::WHITE),
        _ => widgets::paint_cover(ui, &mut app.music.covers, at, radius::LG, cover),
    }
}

/// O fundo do tema volta no alto, onde ficam os botões da janela: a capa pode ser
/// branca como eles.
fn veil(painter: &egui::Painter, band: Rect) {
    let rect = Rect::from_min_size(band.min, vec2(band.width(), titlebar::HEIGHT * 2.5));
    let mut mesh = egui::Mesh::default();
    for (y, alpha) in [(0.0, 0.8), (0.4, 0.65), (1.0, 0.0)] {
        for x in [0.0, 1.0] {
            mesh.colored_vertex(rect.lerp_inside(vec2(x, y)), theme::bg_sidebar().gamma_multiply(alpha));
        }
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Etiquetas pequenas: gênero e ano, quando a biblioteca sabe.
pub fn chips(ui: &mut Ui, labels: &[String]) {
    if labels.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(theme::space::SM);
        for l in labels {
            egui::Frame::NONE
                .fill(theme::text().gamma_multiply(0.13))
                .corner_radius(CornerRadius::same(radius::SM))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| ui.label(RichText::new(l).size(12.0).color(theme::text())));
        }
    });
}

/// O gênero da maioria e o ano, se for um só.
pub fn tags(app: &App, ids: &[i64]) -> Vec<String> {
    let tracks: Vec<_> = ids.iter().filter_map(|i| app.music.track(*i)).collect();
    common(&tracks.iter().map(|t| (t.genre.as_str(), t.year)).collect::<Vec<_>>())
}

fn common(songs: &[(&str, i64)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut count: std::collections::HashMap<String, (usize, &str)> = Default::default();
    for (g, _) in songs {
        let g = g.trim();
        // Rótulo comprido é lista de gêneros ou lixo da etiqueta.
        if !g.is_empty() && g.chars().count() <= 24 {
            count.entry(g.to_lowercase()).or_insert((0, g)).0 += 1;
        }
    }
    if let Some((n, g)) = count.into_values().max_by_key(|(n, _)| *n) {
        if n * 2 > songs.len() {
            out.push(g.to_string());
        }
    }
    if let Some((_, y)) = songs.first() {
        if *y > 0 && songs.iter().all(|s| s.1 == *y) {
            out.push(y.to_string());
        }
    }
    out
}

/// Nome, etiquetas, resumo e botões, apoiados na base da capa. Devolve o botão "Mais".
pub fn hero(app: &mut App, ui: &mut Ui, cover: &CoverRef, name: &str, ids: &[i64], extra: Option<String>) -> egui::Response {
    let p = app.config.lang == Lang::Pt;
    let narrow = theme::is_narrow(ui);
    let total: i64 = ids.iter().filter_map(|i| app.music.track(*i)).map(|t| t.duration_ms).sum();
    let width = (ui.available_width() - if narrow { 108.0 } else { 300.0 }).max(180.0);
    let id = ui.scope_id().with("altura-do-cabecalho");
    let used: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(170.0);
    ui.add_space((app.lib.page_bottom - ui.cursor().min.y - used).max(0.0));
    let block = ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = theme::space::SM;
        let size = if narrow { 26.0 } else { 44.0 };
        ui.add(egui::Label::new(theme::title(name, size)).truncate()).on_hover_text(name);
        chips(ui, &tags(app, ids));
        let mut line = widgets::summary(p, ids.len(), total);
        if let Some(x) = extra {
            line += &format!(", {x}");
        }
        ui.add(egui::Label::new(RichText::new(line).color(theme::text_muted())).wrap());
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!ids.is_empty(), |ui| {
                if widgets::play_button(ui, 50.0, false, tr(p, "Tocar", "Play")).clicked() {
                    app.music.play_all(ids.to_vec(), name);
                }
                ui.add_space(4.0);
                let tip = tr(p, "Tocar em ordem aleatória", "Shuffle play");
                if theme::icon_button(ui, ic::SHUFFLE, 22.0, false, tip).clicked() {
                    app.music.shuffle_all(ids.to_vec(), name);
                }
                let done = app.just_queued(ui.ctx(), Some(ids));
                let (icon, tip) = if done { (ic::CHECK, tr(p, "Na fila", "In the queue")) } else { (ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) };
                if theme::icon_button(ui, icon, 22.0, done, tip).clicked() {
                    app.enqueue(ids, false);
                }
            });
            theme::icon_button(ui, ic::DOTS_THREE, 22.0, false, tr(p, "Mais", "More"))
        })
        .inner
    });
    ui.data_mut(|d| d.insert_temp(id, block.response.rect.height()));
    if block.response.rect.max.y < ui.clip_rect().min.y {
        pinned(app, ui, cover, name, ids, p);
    }
    block.inner
}

/// O cabeçalho encolhido, preso ao alto enquanto a lista rola.
fn pinned(app: &mut App, ui: &Ui, cover: &CoverRef, name: &str, ids: &[i64], p: bool) {
    let clip = ui.clip_rect();
    let left = (ui.max_rect().min.x - clip.min.x).max(0.0);
    egui::Area::new(ui.scope_id().with("cabecalho-preso"))
        .order(egui::Order::Middle)
        .fixed_pos(clip.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(clip.width(), 56.0), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, theme::bg_sidebar());
            let inner = Rect::from_min_max(pos2(rect.min.x + left, rect.min.y), pos2(rect.max.x - left, rect.max.y));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let ui = &mut ui;
            let (art, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            widgets::paint_cover(ui, &mut app.music.covers, art, radius::SM, cover);
            ui.add_enabled_ui(!ids.is_empty(), |ui| {
                if widgets::play_button(ui, 38.0, false, tr(p, "Tocar", "Play")).clicked() {
                    app.music.play_all(ids.to_vec(), name);
                }
            });
            ui.add(egui::Label::new(theme::title(name, 17.0)).truncate());
        });
}

/// O tempo sob o dedo, flutuando acima da barra.
pub fn time_bubble(ui: &Ui, at: egui::Pos2, text: String) {
    let id = ui.scope_id().with("tempo");
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
    let g = painter.layout_no_wrap(text, FontId::new(13.0, theme::bold()), theme::on_accent());
    let size = g.size() + vec2(16.0, 8.0);
    let screen = ui.ctx().content_rect().shrink(4.0);
    let x = at.x.clamp(screen.min.x + size.x / 2.0, screen.max.x - size.x / 2.0);
    let rect = Rect::from_center_size(pos2(x, at.y - 14.0 - size.y / 2.0), size);
    painter.rect_filled(rect, CornerRadius::same(radius::SM), theme::accent());
    painter.galley(rect.center() - g.size() / 2.0, g, theme::on_accent());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_only_say_what_most_songs_agree_on() {
        assert_eq!(common(&[("Rock", 2001), ("rock", 2001), ("Pop", 2001)]).len(), 2);
        assert_eq!(common(&[("Rock", 2001), ("Pop", 1999)]), Vec::<String>::new());
        assert_eq!(common(&[("", 0), ("", 0)]), Vec::<String>::new());
        assert_eq!(common(&[]), Vec::<String>::new());
        assert_eq!(common(&[("Samba", 0)]), ["Samba"]);
    }

    #[test]
    fn crop_never_leaves_the_image() {
        for size in [vec2(900.0, 300.0), vec2(300.0, 900.0), vec2(5.0, 5.0)] {
            let uv = crop(size);
            assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0 && uv.max.y <= 1.0);
        }
    }
}
