//! Editar os dados e a capa de uma música. Grava no próprio arquivo.
//!
//! Ao escolher uma imagem, a pessoa enquadra a capa: arrasta e aproxima até
//! ficar como quer. O que aparece no quadrado é o que vai para o arquivo.

use eframe::egui;
use egui::{Color32, FontId, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::download::engine::{AudioTags, CoverEdit, cover_jpeg, frame_cover};
use crate::music::covers::Art;
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::{self, CoverRef, tr};

pub struct TagEditState {
    pub path: String,
    pub t: AudioTags,
    pub detecting: bool,
    pub cover: CoverEdit,
    preview: Option<TextureHandle>,
    /// Imagem escolhida nesta edição, guardada para reenquadrar.
    picked: Option<Picked>,
    /// Aberto enquanto a pessoa enquadra.
    framing: Option<Frame>,
}

#[derive(Clone)]
struct Picked {
    jpeg: Vec<u8>,
    texture: TextureHandle,
    /// O último enquadramento usado, para reabrir de onde parou.
    frame: Frame,
}

/// Onde o quadrado da capa está na imagem.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    /// 1 = o maior quadrado que cabe; maior que isso aproxima.
    zoom: f32,
    /// Centro, em fração da largura e da altura.
    center: Vec2,
}

const MAX_ZOOM: f32 = 4.0;

impl Default for Frame {
    fn default() -> Self {
        Frame { zoom: 1.0, center: vec2(0.5, 0.5) }
    }
}

impl Frame {
    /// Mantém o quadrado dentro da imagem de `size` pixels.
    fn clamp(&mut self, size: Vec2) {
        self.zoom = self.zoom.clamp(1.0, MAX_ZOOM);
        let half = self.side(size) / 2.0;
        self.center.x = self.center.x.clamp(half / size.x, 1.0 - half / size.x);
        self.center.y = self.center.y.clamp(half / size.y, 1.0 - half / size.y);
    }

    fn side(&self, size: Vec2) -> f32 {
        size.x.min(size.y) / self.zoom
    }

    /// Arrasta a imagem `delta` pontos num quadro de `shown` pontos de lado.
    fn pan(&mut self, delta: Vec2, shown: f32, size: Vec2) {
        let pixels = delta * (self.side(size) / shown);
        self.center -= vec2(pixels.x / size.x, pixels.y / size.y);
        self.clamp(size);
    }

    /// Canto e lado do recorte, em pixels.
    fn crop(&self, size: Vec2) -> (u32, u32, u32) {
        let side = self.side(size);
        let x = (self.center.x * size.x - side / 2.0).max(0.0);
        let y = (self.center.y * size.y - side / 2.0).max(0.0);
        (x.round() as u32, y.round() as u32, side.round() as u32)
    }

    fn uv(&self, size: Vec2) -> Rect {
        let side = self.side(size);
        Rect::from_center_size(self.center.to_pos2(), vec2(side / size.x, side / size.y))
    }
}

impl TagEditState {
    pub fn new(path: String, t: AudioTags) -> Self {
        TagEditState { path, t, detecting: false, cover: CoverEdit::Keep, preview: None, picked: None, framing: None }
    }
}

enum Act {
    Save,
    Cancel,
    DetectBpm,
    PickCover,
    RemoveCover,
    Reframe,
    UseFrame,
    DropFrame,
}

const COVER: f32 = 168.0;

pub fn render(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.tag_editor.take() else { return };
    let p = app.config.lang == Lang::Pt;
    let m = theme::modal(ctx, egui::Id::unique("editar-musica")).show(ctx, |ui| {
        ui.set_width(620.0f32.min(ctx.content_rect().width() - 60.0));
        if ed.framing.is_some() {
            return framing(ui, &mut ed, p);
        }
        ui.label(theme::title(tr(p, "Editar música", "Edit song"), 19.0));
        ui.add_space(8.0);
        let mut act = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            ui.vertical(|ui| {
                ui.set_width(COVER);
                cover(app, ui, &mut ed, p, &mut act);
            });
            ui.vertical(|ui| fields(ui, &mut ed, p, &mut act));
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let named = !ed.t.title.trim().is_empty();
            if ui.add_enabled(named, theme::accent_button(tr(p, "Salvar", "Save"))).clicked() {
                act = Some(Act::Save);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                act = Some(Act::Cancel);
            }
        });
        act
    });
    let close = m.should_close();
    // Esc no enquadramento volta ao editor, sem perder o que foi digitado.
    let back = if ed.framing.is_some() { Act::DropFrame } else { Act::Cancel };
    let act = m.inner.or(close.then_some(back));
    match act {
        Some(Act::Reframe) => ed.framing = ed.picked.as_ref().map(|x| x.frame),
        Some(Act::UseFrame) => {
            if !use_frame(ctx, &mut ed) {
                app.toast(tr(p, "Não consegui recortar essa imagem.", "Couldn't crop that image."), true);
            }
        }
        Some(Act::DropFrame) => ed.framing = None,
        Some(Act::Cancel) => return,
        Some(Act::Save) => return app.save_tags(ed),
        Some(Act::PickCover) => pick(app, ctx, &mut ed, p),
        Some(Act::RemoveCover) => {
            ed.cover = CoverEdit::Remove;
            ed.preview = None;
            ed.picked = None;
        }
        Some(Act::DetectBpm) => app.detect_bpm(&mut ed),
        None => {}
    }
    app.tag_editor = Some(ed);
}

fn cover(app: &mut App, ui: &mut Ui, ed: &mut TagEditState, p: bool, act: &mut Option<Act>) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(COVER), Sense::click());
    let current = Art::Track(ed.path.clone());
    let has = match ed.cover {
        CoverEdit::Keep => app.music.covers.get(&current).is_some(),
        CoverEdit::Set(_) => true,
        CoverEdit::Remove => false,
    };
    match &ed.preview {
        Some(tex) => widgets::paint_texture(ui.painter(), rect, 14, tex.id(), egui::Color32::WHITE),
        None => {
            let mut c = app.music.by_path(&ed.path).map(CoverRef::track).unwrap_or_else(CoverRef::liked);
            c.icon = ic::MUSIC_NOTES;
            c.art = has.then_some(current);
            widgets::paint_cover(ui, &mut app.music.covers, rect, theme::radius::LG, &c);
        }
    }
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius::LG), egui::Color32::from_black_alpha(130));
        theme::paint_icon(
            ui.painter(),
            rect.center(),
            ic::IMAGE,
            FontId::proportional(30.0),
            egui::Color32::WHITE,
        );
    }
    let label = tr(p, "Trocar capa…", "Change cover…");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let wide = vec2(COVER, 34.0);
    if resp.clicked() | ui.add(theme::ghost_button(label).min_size(wide)).clicked() {
        *act = Some(Act::PickCover);
    }
    let adjust = tr(p, "Ajustar enquadramento", "Adjust framing");
    if ed.picked.is_some() && ui.add(theme::ghost_button(adjust).min_size(wide)).clicked() {
        *act = Some(Act::Reframe);
    }
    if has && ui.add(theme::ghost_button(tr(p, "Tirar capa", "Remove cover")).min_size(wide)).clicked() {
        *act = Some(Act::RemoveCover);
    }
}

fn fields(ui: &mut Ui, ed: &mut TagEditState, p: bool, act: &mut Option<Act>) {
    let t = &mut ed.t;
    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
    field(ui, tr(p, "Título", "Title"), &mut t.title);
    field(ui, tr(p, "Artista", "Artist"), &mut t.artist);
    ui.columns(2, |c| {
        field(&mut c[0], tr(p, "Álbum", "Album"), &mut t.album);
        field(&mut c[1], tr(p, "Artista do álbum", "Album artist"), &mut t.album_artist);
    });
    ui.columns(2, |c| {
        field(&mut c[0], tr(p, "Gênero", "Genre"), &mut t.genre);
        field(&mut c[1], tr(p, "Ano", "Year"), &mut t.year);
    });
    ui.columns(3, |c| {
        field(&mut c[0], tr(p, "Faixa nº", "Track no."), &mut t.track);
        field(&mut c[1], tr(p, "Tom", "Key"), &mut t.key);
        field(&mut c[2], "BPM", &mut t.bpm);
    });
    if ed.detecting {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(RichText::new(tr(p, "Ouvindo a música…", "Listening to the song…")).color(theme::text_muted()));
        });
    } else if ui.add(theme::ghost_button(tr(p, "Detectar BPM", "Detect BPM"))).clicked() {
        *act = Some(Act::DetectBpm);
    }
}

pub fn field(ui: &mut Ui, label: &str, value: &mut String) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let l = ui.label(RichText::new(label).size(12.0).color(theme::text_muted()));
        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)))
            .labelled_by(l.id);
    });
}

fn pick(app: &mut App, ctx: &egui::Context, ed: &mut TagEditState, p: bool) {
    let Some(file) = rfd::FileDialog::new()
        .add_filter(tr(p, "Imagem", "Image"), &["jpg", "jpeg", "png", "webp", "bmp", "gif", "tif", "tiff"])
        .pick_file()
    else {
        return;
    };
    if !set_cover(ctx, ed, &file) {
        app.toast(tr(p, "Não consegui abrir essa imagem.", "Couldn't open that image."), true);
    }
}

/// Abre o enquadramento da imagem escolhida. A capa só muda quando a pessoa
/// confirma.
pub fn set_cover(ctx: &egui::Context, ed: &mut TagEditState, image: &std::path::Path) -> bool {
    let Some(jpeg) = cover_jpeg(image) else { return false };
    let Ok(img) = image::load_from_memory(&jpeg) else { return false };
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &img);
    let texture = ctx.load_texture("capa escolhida", pixels, egui::TextureOptions::LINEAR);
    ed.picked = Some(Picked { jpeg, texture, frame: Frame::default() });
    ed.framing = Some(Frame::default());
    true
}

fn use_frame(ctx: &egui::Context, ed: &mut TagEditState) -> bool {
    let (Some(frame), Some(picked)) = (ed.framing.take(), ed.picked.as_mut()) else { return false };
    let (x, y, side) = frame.crop(picked.texture.resolution().map(|n| n as f32).into());
    let Some(jpeg) = frame_cover(&picked.jpeg, x, y, side) else { return false };
    picked.frame = frame;
    ed.preview = widgets::square_texture(ctx, &jpeg);
    ed.cover = CoverEdit::Set(jpeg);
    true
}

/// A tela de enquadrar: arrastar move, a rolagem ou o controle aproximam.
fn framing(ui: &mut Ui, ed: &mut TagEditState, p: bool) -> Option<Act> {
    let (Some(frame), Some(picked)) = (ed.framing.as_mut(), ed.picked.as_ref()) else { return Some(Act::DropFrame) };
    let size: Vec2 = picked.texture.resolution().map(|n| n as f32).into();
    let mut act = None;
    ui.vertical_centered(|ui| {
        ui.label(theme::title(tr(p, "Enquadrar a capa", "Frame the cover"), 19.0));
        let hint = tr(p, "Arraste para posicionar e role para aproximar.", "Drag to position, scroll to zoom.");
        ui.label(RichText::new(hint).size(12.0).color(theme::text_muted()));
        // Cabe também na janela mínima.
        let side = (ui.ctx().content_rect().height() - 270.0).clamp(180.0, 360.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        if resp.dragged() {
            frame.pan(resp.drag_delta(), side, size);
        }
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            frame.zoom *= pinch * (scroll / 400.0).exp();
        }
        if resp.has_focus() {
            let keys = [(egui::Key::ArrowLeft, vec2(1.0, 0.0)), (egui::Key::ArrowRight, vec2(-1.0, 0.0)), (egui::Key::ArrowUp, vec2(0.0, 1.0)), (egui::Key::ArrowDown, vec2(0.0, -1.0))];
            for (key, way) in keys {
                let times = ui.input(|i| i.num_presses(key)) as f32;
                frame.pan(way * times * 8.0, side, size);
            }
        }
        frame.clamp(size);
        ui.painter().image(picked.texture.id(), rect, frame.uv(size), Color32::WHITE);
        // Terços, para alinhar o rosto ou o título do disco.
        let line = Stroke::new(1.0_f32, Color32::from_white_alpha(60));
        for i in [1.0, 2.0] {
            let at = rect.min + Vec2::splat(side * i / 3.0);
            ui.painter().line_segment([pos2(at.x, rect.min.y), pos2(at.x, rect.max.y)], line);
            ui.painter().line_segment([pos2(rect.min.x, at.y), pos2(rect.max.x, at.y)], line);
        }
        ui.painter().rect_stroke(rect, egui::CornerRadius::ZERO, Stroke::new(1.5_f32, theme::accent()), egui::StrokeKind::Outside);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, hint));
        resp.on_hover_cursor(egui::CursorIcon::Grab);
        ui.add(egui::Slider::new(&mut frame.zoom, 1.0..=MAX_ZOOM).show_value(false).text("Zoom"));
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add(theme::accent_button(tr(p, "Usar esta capa", "Use this cover"))).clicked() {
            act = Some(Act::UseFrame);
        }
        if ui.add(theme::ghost_button(tr(p, "Centralizar", "Center"))).clicked() {
            *frame = Frame::default();
        }
        if ui.add(theme::ghost_button(tr(p, "Voltar", "Back"))).clicked() {
            act = Some(Act::DropFrame);
        }
    });
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_stays_inside_the_picture_and_zoom_shrinks_the_square() {
        let wide = vec2(1200.0, 600.0);
        let mut f = Frame::default();
        f.clamp(wide);
        assert_eq!(f.crop(wide), (300, 0, 600), "começa no centro");
        // Arrastar a imagem para a direita mostra o que está à esquerda.
        f.pan(vec2(10_000.0, 500.0), 300.0, wide);
        assert_eq!(f.crop(wide), (0, 0, 600));
        f.zoom = 9.0;
        f.center = vec2(1.0, 1.0);
        f.clamp(wide);
        assert_eq!(f.zoom, MAX_ZOOM);
        assert_eq!(f.crop(wide), (1050, 450, 150));
    }

    #[test]
    fn the_crop_is_the_square_that_was_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("duas-cores.png");
        let img = image::RgbImage::from_fn(400, 200, |x, _| image::Rgb(if x < 200 { [255, 0, 0] } else { [0, 0, 255] }));
        img.save(&file).unwrap();
        let jpeg = cover_jpeg(&file).unwrap();
        let right = frame_cover(&jpeg, 200, 0, 200).unwrap();
        let out = image::load_from_memory(&right).unwrap().to_rgb8();
        assert_eq!(out.dimensions(), (200, 200));
        let px = out.get_pixel(100, 100);
        assert!(px[2] > 200 && px[0] < 60, "veio a metade azul: {px:?}");
    }
}
