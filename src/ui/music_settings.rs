//! Configurações da biblioteca de música e da sincronização com o celular.

use egui::{RichText, Ui};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::ScanState;
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::tr;

pub fn library_card(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Pastas de música", "Music folders"));
        note(ui, tr(p, "As músicas destas pastas entram na biblioteca. Nenhum arquivo é movido nem alterado.", "Songs in these folders join your library. No file is moved or changed."));
        let mut remove = None;
        for (i, dir) in app.config.music_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::FOLDER).color(theme::text_muted()));
                let w = ui.available_width() - 44.0;
                let path = dir.to_string_lossy();
                ui.allocate_ui(egui::vec2(w, 24.0), |ui| {
                    ui.set_min_width(w);
                    ui.add(egui::Label::new(path.as_ref()).truncate()).on_hover_text(path.as_ref());
                });
                if theme::icon_button(ui, ic::X, 15.0, false, tr(p, "Tirar da lista", "Remove from list")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            app.config.music_folders.remove(i);
            app.config.save();
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let add = format!("{}  {}", ic::FOLDER_PLUS, tr(p, "Adicionar pasta", "Add folder"));
            if ui.add(theme::accent_button(&add)).clicked() {
                crate::ui::library_tab::add_folder(app, ctx);
            }
            let state = app.music.scan.lock().unwrap().clone();
            let running = matches!(state, ScanState::Running { .. });
            let again = format!("{}  {}", ic::ARROWS_CLOCKWISE, tr(p, "Procurar agora", "Scan now"));
            let can = !running && !app.config.music_folders.is_empty();
            if ui.add_enabled(can, theme::ghost_button(&again)).clicked() {
                app.music.start_scan(app.config.music_folders.clone(), ctx);
            }
            let text = match state {
                ScanState::Idle => String::new(),
                ScanState::Running { done, total } if p => format!("Lendo {done} de {total}…"),
                ScanState::Running { done, total } => format!("Reading {done} of {total}…"),
                ScanState::Done(r) if p => format!("{} novas, {} no total", r.added, r.found),
                ScanState::Done(r) => format!("{} new, {} in total", r.added, r.found),
            };
            ui.label(RichText::new(text).color(theme::text_muted()));
        });
        ui.add_space(8.0);
        let label = tr(p, "Pôr na biblioteca as músicas que eu baixar", "Add songs I download to the library");
        if theme::check(ui, &mut app.config.auto_library, label).changed() {
            app.config.save();
        }
    });
}

/// O que o app descobre das músicas: medido aqui, ou buscado se a pessoa deixar.
pub fn knowledge_card(app: &mut App, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Conhecer as músicas", "Getting to know your songs"));
        ui.add_space(4.0);
        let mut on = app.config.analyze;
        if theme::check(ui, &mut on, tr(p, "Medir ritmo, tom e energia", "Measure tempo, key and energy")).changed() {
            crate::ui::care_ui::set_analyze(app, on);
        }
        match app.music.jobs.sound.now() {
            Some((done, total)) => note(ui, &if p { format!("Medindo {done} de {total}…") } else { format!("Measuring {done} of {total}…") }),
            None => note(ui, tr(p, "Feito neste computador, uns segundos por música. Alimenta a rádio por humor, os caminhos e as transições.", "Done on this computer, a few seconds per song. Feeds the mood radio, paths and transitions.")),
        }
        if theme::check(ui, &mut app.config.online_lyrics, tr(p, "Buscar letras no LRCLIB", "Find lyrics on LRCLIB")).changed() {
            app.config.save();
        }
        note(ui, tr(p, "Envia nome da música, artista e duração quando você abre a letra de uma música que não tem.", "Sends song name, artist and duration when you open the lyrics of a song that has none."));
        if theme::check(ui, &mut app.config.online_info, tr(p, "Completar dados pelo MusicBrainz", "Fill in details from MusicBrainz")).changed() {
            app.config.save();
        }
        note(ui, tr(p, "Só quando você pede. Envia nome da música e artista; você confere antes de gravar.", "Only when you ask. Sends song name and artist; you check before saving."));
        ui.horizontal_wrapped(|ui| {
            let l = crate::ui::widgets::row_label(ui, tr(p, "Chave do AcoustID", "AcoustID key"));
            let field = egui::TextEdit::singleline(&mut app.config.acoustid_key).desired_width(180.0).margin(egui::vec2(10.0, 7.0));
            if ui.add(field).labelled_by(l.id).lost_focus() {
                app.config.save();
            }
            ui.hyperlink_to(tr(p, "Criar uma, grátis", "Create one, free"), "https://acoustid.org/new-application");
        });
        note(ui, tr(p, "Permite reconhecer uma música sem nome pelo som.", "Lets the app recognize an unnamed song by its sound."));
        // Na horizontal, senão o botão estica até a borda do cartão.
        if ui.horizontal(|ui| ui.add(theme::ghost_button(tr(p, "Ver pendências", "See to-dos"))).clicked()).inner {
            crate::ui::care_ui::open(app);
        }
    });
}

pub fn sync_card(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Celular", "Phone"));
        note(
            ui,
            tr(
                p,
                concat!("Leva músicas, playlists e curtidas para o ", brand!(), " no celular, pela sua rede Wi-Fi. Ligar isto abre uma porta neste computador, só para aparelhos pareados com PIN."),
                concat!("Takes songs, playlists and likes to ", brand!(), " on your phone over your Wi-Fi. Turning this on opens a port on this computer, only for devices paired with a PIN."),
            ),
        );
        let label = tr(p, "Sincronizar com o celular", "Sync with phone");
        if theme::check(ui, &mut app.config.sync_enabled, label).changed() {
            app.config.save();
            app.update_sync(ctx);
        }
        if let Some(e) = &app.sync_error {
            let text = if p { format!("Não foi possível ligar: {e}") } else { format!("Couldn't turn on: {e}") };
            ui.add(egui::Label::new(RichText::new(text).color(theme::danger())).wrap());
        }
        if let Some(server) = &app.sync {
            ui.add_space(6.0);
            match server.pin() {
                Some(pin) => {
                    ui.label(tr(p, "No celular, escolha este computador e digite:", "On your phone, pick this computer and type:"));
                    let spaced = format!("{} {}", &pin[..3], &pin[3..]);
                    ui.label(RichText::new(spaced).font(theme::bold_id(34.0)).color(theme::accent_text()));
                    if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                        server.disarm();
                    }
                }
                None => {
                    let b = format!("{}  {}", ic::DEVICE_MOBILE, tr(p, "Parear um celular", "Pair a phone"));
                    if ui.add(theme::accent_button(&b)).clicked() {
                        server.arm();
                    }
                }
            }
            if let Some(ip) = crate::sync::local_address() {
                let s = if p { "Se ele não aparecer na lista, digite o endereço" } else { "If it isn't listed, type the address" };
                note(ui, &format!("{s} {ip}:{}", server.port));
            }
        }
        if app.sync.is_some() {
            ui.add_space(8.0);
            if theme::check(ui, &mut app.config.remote_control, tr(p, "Deixar o celular controlar o que toca aqui", "Let the phone control what plays here")).changed() {
                app.config.save();
            }
            if theme::check(ui, &mut app.config.sync_history, tr(p, "Levar o histórico de escuta para o celular", "Take the listening history to the phone")).changed() {
                app.config.save();
                if let Some(s) = &app.sync {
                    s.share_history(app.config.sync_history);
                }
            }
            note(ui, tr(p, "O histórico vai direto para o celular pareado e completa a retrospectiva dele.", "The history goes straight to the paired phone and completes its recap."));
        }
        devices(app, ui, p);
    });
}

fn devices(app: &mut App, ui: &mut Ui, p: bool) {
    if app.devices.is_empty() {
        return;
    }
    ui.add_space(10.0);
    theme::section_label(ui, tr(p, "Aparelhos pareados", "Paired devices"));
    let mut revoke = None;
    for d in &app.devices {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::DEVICE_MOBILE).color(theme::text_muted()));
            ui.label(&d.name);
            let when = chrono::DateTime::from_timestamp_millis(d.last_sync_at).filter(|_| d.last_sync_at > 0);
            let text = match when {
                Some(t) => {
                    let t = t.with_timezone(&chrono::Local).format(if p { "%d/%m/%Y %H:%M" } else { "%Y-%m-%d %H:%M" });
                    format!("{} {t}", tr(p, "sincronizou em", "synced on"))
                }
                None => tr(p, "ainda não sincronizou", "not synced yet").to_string(),
            };
            ui.label(RichText::new(text).size(12.5).color(theme::text_muted()));
            if ui.add(theme::ghost_button(tr(p, "Desparear", "Unpair"))).clicked() {
                revoke = Some(d.id.clone());
            }
        });
    }
    if let Some(id) = revoke {
        app.music.lib.revoke_device(&id);
        app.refresh_devices();
    }
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).size(13.0).color(theme::text_muted())).wrap());
    ui.add_space(4.0);
}
