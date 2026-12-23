//! Cartão de backup em Configurações e a confirmação de restaurar.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{RichText, Ui};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::backup::{self, Manifest};
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::tr;

enum Done {
    Created(PathBuf, Result<Manifest, String>),
    Inspected(PathBuf, Result<Manifest, String>),
    Staged(Result<Manifest, String>),
}

#[derive(Default)]
pub struct BackupUi {
    working: bool,
    done: Arc<Mutex<Option<Done>>>,
    /// Arquivo escolhido, esperando a confirmação.
    pub confirm: Option<(PathBuf, Manifest)>,
}

fn run(app: &mut App, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
    app.backup.working = true;
    let (slot, ctx) = (app.backup.done.clone(), ctx.clone());
    std::thread::spawn(move || {
        let r = work();
        *slot.lock().unwrap() = Some(r);
        ctx.request_repaint();
    });
}

pub fn card(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    let data = crate::paths::data_dir();
    theme::card_frame().show(ui, |ui| {
        let w = ui.available_width();
        ui.set_min_width(w);
        ui.set_max_width(w);
        theme::section_label(ui, tr(p, "Backup", "Backup"));
        let what = tr(
            p,
            "Guarda num arquivo só: playlists, curtidas, histórico, ajustes, temas e correções. As músicas em si não entram: copie a pasta delas à parte.",
            "Keeps in a single file: playlists, likes, history, settings, themes and fixes. The songs themselves are not included: copy their folder separately.",
        );
        ui.add(egui::Label::new(RichText::new(what).size(13.0).color(theme::text_muted())).wrap());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let free = !app.backup.working;
            let save = format!("{}  {}", ic::FLOPPY_DISK, tr(p, "Fazer backup…", "Back up…"));
            if ui.add_enabled(free, theme::accent_button(&save)).clicked() {
                let name = format!("Volumen-{}.zip", chrono::Local::now().format("%Y-%m-%d"));
                if let Some(mut f) = rfd::FileDialog::new().add_filter("Backup", &["zip"]).set_file_name(name).save_file() {
                    if f.extension().is_none() {
                        f.set_extension("zip");
                    }
                    app.config.save();
                    app.music.save();
                    let data = data.clone();
                    run(app, ctx, move || Done::Created(f.clone(), backup::create(&data, &f)));
                }
            }
            let load = format!("{}  {}", ic::CLOCK_COUNTER_CLOCKWISE, tr(p, "Restaurar…", "Restore…"));
            if ui.add_enabled(free, theme::ghost_button(&load)).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Backup", &["zip"]).pick_file() {
                    run(app, ctx, move || Done::Inspected(f.clone(), backup::inspect(&f)));
                }
            }
            if !free {
                ui.add(egui::Spinner::new().color(theme::accent_text()));
            }
        });
    });
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    let p = app.config.lang == Lang::Pt;
    let done = app.backup.done.lock().unwrap().take();
    if let Some(done) = done {
        app.backup.working = false;
        let bad = |e: String| {
            crate::applog::error(&format!("backup: {e}"));
            format!("{}: {}", tr(p, "Não deu certo", "That didn't work"), backup::explain(&e, p))
        };
        match done {
            Done::Created(f, Ok(_)) => {
                let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                app.toast(if p { format!("Backup salvo em {name}") } else { format!("Backup saved to {name}") }, false);
            }
            Done::Inspected(f, Ok(m)) => app.backup.confirm = Some((f, m)),
            Done::Staged(Ok(_)) => restart(app, ctx, p),
            Done::Created(_, Err(e)) | Done::Inspected(_, Err(e)) | Done::Staged(Err(e)) => app.toast(bad(e), true),
        }
    }
    let Some((file, m)) = app.backup.confirm.take() else { return };
    let busy = app.busy_for_update();
    let modal = theme::modal(ctx, egui::Id::unique("restaurar-backup")).show(ctx, |ui| {
        ui.set_width(430.0f32.min(ctx.content_rect().width() - 60.0));
        ui.label(theme::title(tr(p, "Restaurar este backup?", "Restore this backup?"), 19.0));
        let when = chrono::DateTime::from_timestamp(m.created_at, 0).unwrap_or_default().with_timezone(&chrono::Local);
        let when = when.format(if p { "%d/%m/%Y às %H:%M" } else { "%Y-%m-%d %H:%M" });
        let what = if p {
            format!("Feito em {when}, na versão {}: {} músicas na lista, {} playlists e {} reproduções.", m.version, m.tracks, m.playlists, m.plays)
        } else {
            format!("Made on {when}, version {}: {} songs listed, {} playlists and {} plays.", m.version, m.tracks, m.playlists, m.plays)
        };
        ui.add(egui::Label::new(what).wrap());
        let note = tr(
            p,
            "Ele toma o lugar do que está no app hoje, e o app reabre. O que havia fica guardado na pasta de dados, em “antes-da-restauracao”. Nenhum arquivo de música é tocado.",
            "It replaces what is in the app today, and the app reopens. What was there is kept in the data folder, under “antes-da-restauracao”. No song file is touched.",
        );
        ui.add(egui::Label::new(RichText::new(note).color(theme::text_muted())).wrap());
        if busy {
            let wait = tr(p, "Espere os downloads terminarem.", "Wait for the downloads to finish.");
            ui.label(RichText::new(wait).color(theme::danger()));
        }
        ui.add_space(4.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, theme::accent_button(tr(p, "Restaurar e reabrir", "Restore and reopen"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match modal.inner.or(modal.should_close().then_some(false)) {
        Some(true) => {
            let data = crate::paths::data_dir();
            run(app, ctx, move || Done::Staged(backup::stage(&data, &file)));
        }
        Some(false) => {}
        None => app.backup.confirm = Some((file, m)),
    }
}

/// Abre outra cópia do app, que espera esta fechar, e fecha.
fn restart(app: &mut App, ctx: &egui::Context, p: bool) {
    let opened = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn());
    match opened {
        Ok(_) => {
            app.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Já está tudo pronto: basta a pessoa reabrir.
        Err(_) => app.toast(tr(p, "Pronto. Feche e abra o app para terminar.", "Ready. Close and reopen the app to finish."), false),
    }
}
