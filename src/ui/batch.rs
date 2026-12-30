//! Mudar várias músicas de uma vez: edição em lote e limpeza de títulos.
//!
//! Antes de cada arquivo ser regravado, o que ele tinha vai para o banco: "Desfazer"
//! devolve tudo, inclusive depois de fechar o app. Uma música por vez, dividida
//! entre os quadros, para a tela não travar nem a que está tocando engasgar.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{FontId, RichText, Sense, TextureHandle, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use serde::{Deserialize, Serialize};

use crate::app::{App, Undo};
use crate::download::engine::{AudioTags, CoverEdit, cover_jpeg};
use crate::music::covers::{embedded, own_cover};
use crate::music::titles;
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

const FRAME_BUDGET: Duration = Duration::from_millis(25);

#[derive(Default)]
pub struct BatchUi {
    pub edit: Option<Edit>,
    pub clean: Option<Vec<Row>>,
    run: Option<Run>,
}

/// Um campo da edição em lote. Só muda as músicas se a pessoa mexer nele.
#[derive(Default)]
pub struct Field {
    pub value: String,
    before: String,
    mixed: bool,
}

impl Field {
    fn of(values: impl Iterator<Item = String>) -> Self {
        let mut values = values.peekable();
        let first = values.peek().cloned().unwrap_or_default();
        let mixed = values.any(|v| v != first);
        let value = if mixed { String::new() } else { first };
        Field { before: value.clone(), value, mixed }
    }

    fn changed(&self) -> Option<String> {
        (self.value.trim() != self.before.trim()).then(|| self.value.trim().to_string())
    }
}

pub struct Edit {
    pub ids: Vec<i64>,
    pub artist: Field,
    pub album: Field,
    pub album_artist: Field,
    pub genre: Field,
    pub year: Field,
    pub cover: CoverEdit,
    preview: Option<TextureHandle>,
}

/// Uma linha da limpeza de títulos.
pub struct Row {
    pub id: i64,
    pub on: bool,
    old: (String, String),
    new: (String, String),
}

#[derive(Clone, Default)]
struct Patch {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    genre: Option<String>,
    year: Option<String>,
    cover: CoverEdit,
}

/// Como a música estava.
#[derive(Serialize, Deserialize)]
struct Before {
    tags: AudioTags,
    title: String,
    artist: String,
    album: String,
    /// A capa era a guardada pelo app, e não a do arquivo.
    own_cover: bool,
}

enum Work {
    Change(i64, Box<Patch>),
    Restore(i64, String, Option<Vec<u8>>),
}

struct Run {
    batch: i64,
    todo: VecDeque<Work>,
    total: usize,
    done: usize,
    /// Mudaram só na biblioteca: o arquivo não aceitou.
    only_here: usize,
    undoing: bool,
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

pub fn open_edit(app: &mut App, ids: Vec<i64>) {
    let all: Vec<_> = ids.iter().filter_map(|i| app.music.track(*i)).filter(|t| !t.missing).collect();
    let ids = all.iter().map(|t| t.id).collect();
    let year = |y: i64| if y > 0 { y.to_string() } else { String::new() };
    app.batch.edit = Some(Edit {
        ids,
        artist: Field::of(all.iter().map(|t| t.artist.clone())),
        album: Field::of(all.iter().map(|t| t.album.clone())),
        album_artist: Field::of(all.iter().map(|t| t.album_artist.clone())),
        genre: Field::of(all.iter().map(|t| t.genre.clone())),
        year: Field::of(all.iter().map(|t| year(t.year))),
        cover: CoverEdit::Keep,
        preview: None,
    });
}

/// Mostra o que mudaria, sem gravar nada. Sem músicas dadas, olha a biblioteca toda.
pub fn open_clean(app: &mut App, ids: Option<Vec<i64>>) {
    let rows: Vec<Row> = app
        .music
        .tracks
        .iter()
        .filter(|t| !t.missing && ids.as_ref().is_none_or(|v| v.contains(&t.id)))
        .filter_map(|t| {
            let new = titles::clean(&t.title, &t.artist);
            let old = (t.title.clone(), t.artist.clone());
            (new != old).then_some(Row { id: t.id, on: true, old, new })
        })
        .collect();
    if rows.is_empty() {
        let p = pt(app);
        return app.toast(tr(p, "Os títulos já estão limpos.", "The titles are already clean."), false);
    }
    app.batch.clean = Some(rows);
}

/// Campos a trocar numa música, vindos de fora.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fill {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
}

/// Grava os campos dados em cada música, como uma edição em lote que se desfaz.
pub fn fill(app: &mut App, songs: Vec<(i64, Fill)>) {
    let work = songs.into_iter().map(|(id, f)| {
        let Fill { title, artist, album, album_artist, genre, year } = f;
        Work::Change(id, Box::new(Patch { title, artist, album, album_artist, genre, year, cover: CoverEdit::Keep }))
    });
    start(app, work.collect(), None);
}

fn start(app: &mut App, work: Vec<Work>, undoing: Option<i64>) {
    if work.is_empty() || app.batch.run.is_some() {
        return;
    }
    let batch = undoing.unwrap_or_else(crate::music::library::now_ms);
    app.batch.run = Some(Run { batch, total: work.len(), todo: work.into(), done: 0, only_here: 0, undoing: undoing.is_some() });
}

pub fn undo(app: &mut App, batch: i64) {
    let items = app.music.lib.undo_items(batch);
    start(app, items.into_iter().map(|(id, tags, cover)| Work::Restore(id, tags, cover)).collect(), Some(batch));
}

/// Anda com o trabalho. Fica em `App::background`: continua com a janela minimizada.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(mut run) = app.batch.run.take() else { return };
    let start = Instant::now();
    while start.elapsed() < FRAME_BUDGET {
        let Some(work) = run.todo.pop_front() else { return finish(app, run) };
        let ok = match work {
            Work::Change(id, patch) => change(app, run.batch, id, &patch),
            Work::Restore(id, tags, cover) => restore(app, id, &tags, cover),
        };
        run.done += 1;
        run.only_here += usize::from(!ok);
    }
    app.batch.run = Some(run);
    ctx.request_repaint();
}

fn finish(app: &mut App, run: Run) {
    let p = pt(app);
    app.lib.selected.clear();
    if run.undoing {
        app.music.lib.drop_undo(run.batch);
        return app.toast(tr(p, "Edição em lote desfeita", "Batch edit undone"), false);
    }
    let mut text = if p { format!("{} músicas atualizadas", run.done) } else { format!("{} songs updated", run.done) };
    if run.only_here > 0 {
        text += &if p {
            format!(" ({} só no app: o arquivo não aceitou)", run.only_here)
        } else {
            format!(" ({} in the app only: the file didn't take it)", run.only_here)
        };
    }
    app.toast_with(text, Undo::Batch(run.batch));
}

/// Muda uma música. `false` = o arquivo não aceitou e ficou só na biblioteca.
fn change(app: &mut App, batch: i64, id: i64, patch: &Patch) -> bool {
    let Some(t) = app.music.track(id).cloned() else { return true };
    let tags = app.current_tags(&t.path);
    let own = std::fs::read(own_cover(&t.path)).ok();
    let before = Before { tags: tags.clone(), title: t.title, artist: t.artist, album: t.album, own_cover: own.is_some() };
    let picture = (patch.cover != CoverEdit::Keep)
        .then(|| own.unwrap_or_else(|| embedded(std::path::Path::new(&t.path)).unwrap_or_default()));
    let json = serde_json::to_string(&before).unwrap_or_default();
    // Sem poder desfazer, não mexe no arquivo.
    if !app.music.lib.save_undo(batch, id, &json, picture.as_deref()) {
        return false;
    }
    // O que a pessoa vê na lista é o ponto de partida, não a etiqueta escondida.
    let mut new = AudioTags { title: before.title, artist: before.artist, album: before.album, ..tags };
    for (to, from) in [
        (&mut new.title, &patch.title),
        (&mut new.artist, &patch.artist),
        (&mut new.album, &patch.album),
        (&mut new.album_artist, &patch.album_artist),
        (&mut new.genre, &patch.genre),
        (&mut new.year, &patch.year),
    ] {
        if let Some(v) = from {
            to.clone_from(v);
        }
    }
    let (saved, _) = app.write_song(&t.path, &new, &patch.cover);
    if let Err(e) = &saved {
        crate::applog::info(&format!("edição em lote, {}: {e}", t.path));
    }
    saved.is_ok()
}

fn restore(app: &mut App, id: i64, json: &str, picture: Option<Vec<u8>>) -> bool {
    let (Some(path), Ok(b)) = (app.music.track(id).map(|t| t.path.clone()), serde_json::from_str::<Before>(json)) else {
        return true;
    };
    let cover = match &picture {
        Some(_) if b.own_cover => CoverEdit::Keep,
        Some(bytes) if bytes.is_empty() => CoverEdit::Remove,
        Some(bytes) => CoverEdit::Set(bytes.clone()),
        None => CoverEdit::Keep,
    };
    let (saved, _) = app.write_song(&path, &b.tags, &cover);
    if let (Some(bytes), true) = (picture, b.own_cover) {
        crate::paths::write_atomic(&own_cover(&path), &bytes).ok();
        app.music.covers.forget(&crate::music::covers::Art::Track(path.clone()));
    } else if saved.is_err() && cover == CoverEdit::Remove {
        // Não tinha capa nem no arquivo nem aqui.
        std::fs::remove_file(own_cover(&path)).ok();
    }
    app.music.lib.update_tags(&path, &b.title, &b.artist, &b.album);
    saved.is_ok()
}

// ---------------------------------------------------------------------- telas

pub fn render(app: &mut App, ctx: &egui::Context) {
    render_edit(app, ctx);
    render_clean(app, ctx);
    let p = pt(app);
    let Some(run) = &mut app.batch.run else { return };
    let mut stop = false;
    theme::modal(ctx, egui::Id::unique("lote-andamento")).show(ctx, |ui| {
        ui.set_width(340.0);
        let title = if run.undoing { tr(p, "Desfazendo…", "Undoing…") } else { tr(p, "Atualizando as músicas…", "Updating songs…") };
        ui.label(theme::title(title, 18.0));
        ui.add(egui::ProgressBar::new(run.done as f32 / run.total as f32).text(format!("{}/{}", run.done, run.total)));
        // Parar um desfazer no meio deixaria metade de cada jeito.
        if !run.undoing {
            stop = ui.add(theme::ghost_button(tr(p, "Parar", "Stop"))).clicked();
        }
    });
    if stop {
        run.todo.clear();
    }
}

fn render_edit(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.batch.edit.take() else { return };
    let p = pt(app);
    let n = ed.ids.len();
    let m = theme::modal(ctx, egui::Id::unique("editar-lote")).show(ctx, |ui| {
        ui.set_width(560.0f32.min(ctx.content_rect().width() - 60.0));
        let title = if p { format!("Editar {n} músicas") } else { format!("Edit {n} songs") };
        ui.label(theme::title(title, 19.0));
        let hint = tr(p, "Só muda o que você preencher. Dá para desfazer depois.", "Only what you fill in changes. You can undo it later.");
        ui.label(RichText::new(hint).color(theme::text_muted()));
        ui.add_space(4.0);
        let mut out = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.vertical(|ui| {
                ui.set_width(130.0);
                cover(ui, &mut ed, p, &mut out);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                line(ui, tr(p, "Artista", "Artist"), &mut ed.artist, p);
                line(ui, tr(p, "Álbum", "Album"), &mut ed.album, p);
                line(ui, tr(p, "Artista do álbum", "Album artist"), &mut ed.album_artist, p);
                ui.columns(2, |c| {
                    line(&mut c[0], tr(p, "Gênero", "Genre"), &mut ed.genre, p);
                    line(&mut c[1], tr(p, "Ano", "Year"), &mut ed.year, p);
                });
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = if p { format!("Aplicar em {n}") } else { format!("Apply to {n}") };
            if ui.add_enabled(patch(&ed).is_some() && n > 0, theme::accent_button(&label)).clicked() {
                out = Some(Act::Apply);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(Act::Close);
            }
        });
        out
    });
    let close = m.should_close().then_some(Act::Close);
    match m.inner.or(close) {
        Some(Act::Close) => return,
        Some(Act::Apply) => {
            if let Some(patch) = patch(&ed) {
                let work = ed.ids.iter().map(|id| Work::Change(*id, Box::new(patch.clone()))).collect();
                return start(app, work, None);
            }
        }
        Some(Act::Pick) => {
            let types = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "tif", "tiff"];
            if let Some(f) = rfd::FileDialog::new().add_filter(tr(p, "Imagem", "Image"), &types).pick_file() {
                if !set_cover(ctx, &mut ed, &f) {
                    app.toast(tr(p, "Não consegui abrir essa imagem.", "Couldn't open that image."), true);
                }
            }
        }
        Some(Act::Keep) => {
            ed.cover = CoverEdit::Keep;
            ed.preview = None;
        }
        None => {}
    }
    app.batch.edit = Some(ed);
}

enum Act {
    Apply,
    Close,
    Pick,
    Keep,
}

/// A mesma capa para todas, quadrada pelo centro.
pub fn set_cover(ctx: &egui::Context, ed: &mut Edit, image: &std::path::Path) -> bool {
    let Some(jpeg) = cover_jpeg(image) else { return false };
    ed.preview = widgets::square_texture(ctx, &jpeg);
    ed.cover = CoverEdit::Set(jpeg);
    ed.preview.is_some()
}

fn patch(ed: &Edit) -> Option<Patch> {
    let x = Patch {
        title: None,
        artist: ed.artist.changed(),
        album: ed.album.changed(),
        album_artist: ed.album_artist.changed(),
        genre: ed.genre.changed(),
        year: ed.year.changed(),
        cover: ed.cover.clone(),
    };
    let any = x.artist.is_some() || x.album.is_some() || x.album_artist.is_some() || x.genre.is_some() || x.year.is_some();
    (any || x.cover != CoverEdit::Keep).then_some(x)
}

fn cover(ui: &mut Ui, ed: &mut Edit, p: bool, out: &mut Option<Act>) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(130.0), Sense::click());
    match &ed.preview {
        Some(tex) => widgets::paint_texture(ui.painter(), rect, 12, tex.id(), egui::Color32::WHITE),
        None => {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius::MD), theme::bg_card_hover());
            theme::paint_icon(ui.painter(), rect.center(), ic::IMAGE, FontId::proportional(34.0), theme::text_faint());
        }
    }
    let label = tr(p, "Capa para todas…", "Cover for all…");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let wide = vec2(130.0, 32.0);
    if resp.clicked() | ui.add(theme::ghost_button(label).min_size(wide)).clicked() {
        *out = Some(Act::Pick);
    }
    // O lugar fica reservado: a janela não muda de tamanho ao escolher a capa.
    let keep = theme::ghost_button(tr(p, "Manter as de hoje", "Keep current")).min_size(wide);
    if ui.add_visible(ed.preview.is_some(), keep).clicked() {
        *out = Some(Act::Keep);
    }
}

fn line(ui: &mut Ui, label: &str, f: &mut Field, p: bool) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let l = ui.label(RichText::new(label).size(12.0).color(theme::text_muted()));
        let hint = if f.mixed { tr(p, "Valores diferentes", "Different values") } else { "" };
        ui.add(egui::TextEdit::singleline(&mut f.value).hint_text(hint).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)))
            .labelled_by(l.id);
    });
}

fn render_clean(app: &mut App, ctx: &egui::Context) {
    let Some(mut rows) = app.batch.clean.take() else { return };
    let p = pt(app);
    let m = theme::modal(ctx, egui::Id::unique("limpar-titulos")).show(ctx, |ui| {
        ui.set_width(660.0f32.min(ctx.content_rect().width() - 60.0));
        ui.label(theme::title(tr(p, "Limpar títulos", "Clean up titles"), 19.0));
        let hint = tr(
            p,
            "Confira antes: embaixo de cada nome está como ele ficaria. A mudança vai para o arquivo e dá para desfazer.",
            "Check first: below each name is what it would become. The change goes into the file and can be undone.",
        );
        ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
        let on = rows.iter().filter(|r| r.on).count();
        ui.horizontal(|ui| {
            for (label, v) in [(tr(p, "Marcar todas", "Check all"), true), (tr(p, "Desmarcar todas", "Uncheck all"), false)] {
                if ui.add(theme::ghost_button(label)).clicked() {
                    rows.iter_mut().for_each(|r| r.on = v);
                }
            }
        });
        let height = (ctx.content_rect().height() - 330.0).clamp(100.0, 420.0);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show_rows(ui, 46.0, rows.len(), |ui, range| {
            for r in &mut rows[range] {
                clean_row(ui, r);
            }
        });
        let mut out = None;
        ui.horizontal(|ui| {
            let label = if p { format!("Limpar {on} títulos") } else { format!("Clean {on} titles") };
            if ui.add_enabled(on > 0, theme::accent_button(&label)).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match m.inner.or(m.should_close().then_some(false)) {
        Some(true) => {
            let work = rows.into_iter().filter(|r| r.on).map(|r| {
                let artist = (r.new.1 != r.old.1).then_some(r.new.1);
                Work::Change(r.id, Box::new(Patch { title: Some(r.new.0), artist, ..Default::default() }))
            });
            let work = work.collect();
            start(app, work, None);
        }
        Some(false) => {}
        None => app.batch.clean = Some(rows),
    }
}

fn clean_row(ui: &mut Ui, r: &mut Row) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    row.add(egui::Checkbox::without_text(&mut r.on));
    let x = row.cursor().min.x + 4.0;
    let name = |(t, a): &(String, String)| if a.is_empty() { t.clone() } else { format!("{t} — {a}") };
    let w = rect.max.x - x - 10.0;
    let old = theme::elided(ui.painter(), &name(&r.old), FontId::proportional(12.0), theme::text_muted(), w);
    ui.painter().galley(pos2(x, rect.min.y + 2.0), old, theme::text_muted());
    let fg = if r.on { theme::text() } else { theme::text_faint() };
    let new = theme::elided(ui.painter(), &name(&r.new), theme::bold_id(14.0), fg, w);
    ui.painter().galley(pos2(x, rect.min.y + 20.0), new, fg);
}
