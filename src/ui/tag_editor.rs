//! Editar os dados e a capa de uma música. Grava no próprio arquivo.

use eframe::egui;
use egui::{FontId, RichText, Sense, TextureHandle, Ui, Vec2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::download::engine::{AudioTags, CoverEdit, cover_jpeg};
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
}

impl TagEditState {
    pub fn new(path: String, t: AudioTags) -> Self {
        TagEditState { path, t, detecting: false, cover: CoverEdit::Keep, preview: None }
    }
}

enum Act {
    Save,
    Cancel,
    DetectBpm,
    PickCover,
    RemoveCover,
}

const COVER: f32 = 168.0;

pub fn render(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.tag_editor.take() else { return };
    let p = app.config.lang == Lang::Pt;
    let m = egui::Modal::new(egui::Id::unique("editar-musica")).show(ctx, |ui| {
        ui.set_width(620.0f32.min(ctx.content_rect().width() - 60.0));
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
    let act = m.inner.or(close.then_some(Act::Cancel));
    match act {
        Some(Act::Cancel) => return,
        Some(Act::Save) => return app.save_tags(ed),
        Some(Act::PickCover) => pick(app, ctx, &mut ed, p),
        Some(Act::RemoveCover) => {
            ed.cover = CoverEdit::Remove;
            ed.preview = None;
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
            widgets::paint_cover(ui, &mut app.music.covers, rect, 14, &c);
        }
    }
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(14), egui::Color32::from_black_alpha(130));
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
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
    if has && ui.add(theme::ghost_button(tr(p, "Tirar capa", "Remove cover")).min_size(wide)).clicked() {
        *act = Some(Act::RemoveCover);
    }
}

fn fields(ui: &mut Ui, ed: &mut TagEditState, p: bool, act: &mut Option<Act>) {
    let t = &mut ed.t;
    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
    field(ui, tr(p, "Título", "Title"), &mut t.title);
    field(ui, tr(p, "Artista", "Artist"), &mut t.artist);
    field(ui, tr(p, "Álbum", "Album"), &mut t.album);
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

fn field(ui: &mut Ui, label: &str, value: &mut String) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let l = ui.label(RichText::new(label).size(12.5).color(theme::text_muted()));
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

pub fn set_cover(ctx: &egui::Context, ed: &mut TagEditState, image: &std::path::Path) -> bool {
    let Some(jpeg) = cover_jpeg(image) else { return false };
    ed.preview = widgets::square_texture(ctx, &jpeg);
    ed.cover = CoverEdit::Set(jpeg);
    ed.preview.is_some()
}
