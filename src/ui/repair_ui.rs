//! Tela do conserto da biblioteca: arquivos que mudaram de lugar e repetidas.
//! Nada acontece sem um clique, e arquivo só vai para a Lixeira.

use std::path::Path;
use std::sync::{Arc, Mutex};

use egui::{RichText, Ui};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::library::Library;
use crate::music::repair::{self, Moved};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::dialog;
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

pub struct Group {
    pub on: bool,
    /// Quem fica.
    pub keep: i64,
    pub ids: Vec<i64>,
}

pub struct Found {
    pub moved: Vec<(bool, Moved)>,
    pub groups: Vec<Group>,
    /// Sumidas que não apareceram em lugar nenhum.
    pub lost: usize,
}

#[derive(Default)]
pub struct RepairUi {
    open: bool,
    found: Arc<Mutex<Option<Result<Found, String>>>>,
    /// As cópias vão para a Lixeira.
    trash: bool,
    /// Já pediu para juntar, falta confirmar.
    sure: bool,
}

pub fn open(app: &mut App, ctx: &egui::Context) {
    app.repair = RepairUi { open: true, trash: true, ..Default::default() };
    let mut roots = app.config.music_folders.clone();
    roots.push(app.config.default_download_dir.clone());
    let (slot, db, ctx) = (app.repair.found.clone(), app.music.db_path().to_path_buf(), ctx.clone());
    std::thread::spawn(move || {
        let found = Library::open(&db).map_err(|e| e.to_string()).map(|lib| search(&lib, &roots));
        *slot.lock().unwrap() = Some(found);
        ctx.request_repaint();
    });
}

pub fn search(lib: &Library, roots: &[std::path::PathBuf]) -> Found {
    let moved = repair::find_moved(lib, roots);
    let tracks = lib.tracks();
    let gone = tracks.iter().filter(|t| !Path::new(&t.path).is_file()).count();
    let here: Vec<_> = tracks.into_iter().filter(|t| Path::new(&t.path).is_file()).collect();
    let groups = repair::duplicates(&here).into_iter().map(|ids| Group { on: true, keep: ids[0], ids });
    Found { lost: gone - moved.len(), groups: groups.collect(), moved: moved.into_iter().map(|m| (true, m)).collect() }
}

#[derive(Clone, Copy)]
enum Act {
    Relink,
    Merge,
    Close,
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    if !app.repair.open {
        return;
    }
    let p = app.config.lang == Lang::Pt;
    let slot = app.repair.found.clone();
    let mut found = slot.lock().unwrap();
    let height = (ctx.content_rect().height() - 250.0).clamp(150.0, 480.0);
    let (act, close) = dialog(ctx, "conserto", 640.0, |ui| {
        ui.label(theme::title(tr(p, "Arquivos perdidos e repetidas", "Lost files and duplicates"), 19.0));
        let mut act = None;
        match &mut *found {
            None => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(theme::accent_text()));
                    ui.label(tr(p, "Procurando nas suas pastas…", "Looking through your folders…"));
                });
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e.as_str()).color(theme::danger()));
            }
            Some(Ok(f)) => {
                egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                    moved(ui, f, p, &mut act);
                    ui.add_space(12.0);
                    groups(app, ui, f, p, &mut act);
                });
            }
        }
        ui.add_space(4.0);
        if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
            act = Some(Act::Close);
        }
        act
    });
    match (act.or(close.then_some(Act::Close)), &mut *found) {
        (Some(Act::Relink), Some(Ok(f))) => relink(app, f, p),
        (Some(Act::Merge), Some(Ok(f))) => merge(app, f, p),
        (Some(Act::Close), _) => app.repair.open = false,
        _ => {}
    }
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).size(13.0).color(theme::text_muted())).wrap());
}

fn moved(ui: &mut Ui, f: &mut Found, p: bool, act: &mut Option<Act>) {
    ui.label(theme::title(tr(p, "Mudaram de lugar", "Moved files"), 16.0));
    if f.moved.is_empty() {
        note(ui, tr(p, "Nenhum arquivo encontrado em outro lugar.", "No file was found somewhere else."));
    } else {
        note(ui, tr(p, "Achei estes arquivos em outra pasta. Religar mantém curtidas, playlists e reproduções.", "These files turned up in another folder. Relinking keeps likes, playlists and plays."));
        for (on, m) in &mut f.moved {
            ui.horizontal(|ui| {
                ui.add(egui::Checkbox::without_text(on));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(&m.title).font(theme::bold_id(14.0))).truncate());
                    ui.add(egui::Label::new(RichText::new(&m.new).size(12.0).color(theme::text_muted())).truncate()).on_hover_text(&m.new);
                });
            });
        }
        let n = f.moved.iter().filter(|x| x.0).count();
        let label = if p { format!("Religar {n}") } else { format!("Relink {n}") };
        if ui.add_enabled(n > 0, theme::accent_button(&label)).clicked() {
            *act = Some(Act::Relink);
        }
    }
    if f.lost > 0 {
        let s = if p {
            format!("{} continuam sem arquivo. Se estão em outro disco, ligue-o ou adicione a pasta em Configurações.", f.lost)
        } else {
            format!("{} still have no file. If they are on another drive, plug it in or add the folder in Settings.", f.lost)
        };
        note(ui, &s);
    }
}

fn groups(app: &mut App, ui: &mut Ui, f: &mut Found, p: bool, act: &mut Option<Act>) {
    ui.label(theme::title(tr(p, "Repetidas", "Duplicates"), 16.0));
    if f.groups.is_empty() {
        return note(ui, tr(p, "Nenhuma música repetida.", "No duplicate songs."));
    }
    note(ui, tr(p, "Mesmo título, artista e duração. A marcada fica e herda curtida, playlists e reproduções das outras.", "Same title, artist and length. The selected one stays and takes the likes, playlists and plays of the others."));
    for g in &mut f.groups {
        ui.push_id(g.ids[0], |ui| {
            let name = app.music.track(g.ids[0]).map(|t| format!("{} — {}", t.title, widgets::artist_label(t, p))).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.add(egui::Checkbox::without_text(&mut g.on));
                ui.add(egui::Label::new(RichText::new(name).font(theme::bold_id(14.0))).truncate());
            });
            ui.add_enabled_ui(g.on, |ui| {
                for id in &g.ids {
                    let Some(t) = app.music.track(*id) else { continue };
                    ui.horizontal(|ui| {
                        ui.add_space(26.0);
                        ui.radio_value(&mut g.keep, *id, "");
                        let text = format!("{} · {}", widgets::clock(t.duration_ms.max(0) as u64), t.path);
                        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::text_muted())).truncate()).on_hover_text(&t.path);
                    });
                }
            });
        });
    }
    let copies: usize = f.groups.iter().filter(|g| g.on).map(|g| g.ids.len() - 1).sum();
    let label = tr(p, "Mandar as cópias para a Lixeira (sem isso, a próxima varredura as traz de volta)", "Send the copies to the Recycle Bin (otherwise the next scan brings them back)");
    if theme::check(ui, &mut app.repair.trash, label).changed() {
        app.repair.sure = false;
    }
    let label = match (app.repair.sure && app.repair.trash, p) {
        (true, true) => format!("{}  Confirmar: {copies} arquivos para a Lixeira", ic::TRASH),
        (true, false) => format!("{}  Confirm: {copies} files to the Recycle Bin", ic::TRASH),
        (false, true) => format!("Juntar as repetidas ({copies})"),
        (false, false) => format!("Merge duplicates ({copies})"),
    };
    if ui.add_enabled(copies > 0, theme::accent_button(&label)).clicked() {
        if app.repair.trash && !app.repair.sure {
            app.repair.sure = true;
        } else {
            *act = Some(Act::Merge);
        }
    }
}

fn relink(app: &mut App, f: &mut Found, p: bool) {
    let mut n = 0;
    f.moved.retain(|(on, m)| {
        let done = *on && repair::relink(&app.music.lib, m).is_ok();
        n += usize::from(done);
        !done
    });
    app.toast(if p { format!("{n} músicas religadas") } else { format!("{n} songs relinked") }, false);
}

fn merge(app: &mut App, f: &mut Found, p: bool) {
    let (mut n, mut failed) = (0, 0);
    for g in f.groups.iter().filter(|g| g.on) {
        for id in g.ids.iter().filter(|i| **i != g.keep) {
            let Some(path) = app.music.track(*id).map(|t| t.path.clone()) else { continue };
            // Primeiro o arquivo: se ele não for, a música fica inteira como está.
            if app.repair.trash {
                let gone = app.music.with_file_free(&path, || trash::delete(&path));
                if let Err(e) = gone {
                    crate::applog::error(&format!("lixeira, {path}: {e}"));
                    failed += 1;
                    continue;
                }
            }
            match repair::merge(&app.music.lib, g.keep, *id) {
                Ok(()) => n += 1,
                Err(e) => {
                    crate::applog::error(&format!("juntar repetidas: {e}"));
                    failed += 1;
                }
            }
        }
    }
    f.groups.retain(|g| !g.on);
    app.repair.sure = false;
    let mut text = if p { format!("{n} repetidas juntadas") } else { format!("{n} duplicates merged") };
    if failed > 0 {
        text += &if p { format!("; {failed} não deram certo") } else { format!("; {failed} didn't work") };
    }
    app.toast(text, failed > 0);
}
