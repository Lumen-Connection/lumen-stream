//! Revisão da letra sincronizada: o LRC gerado aparece num editor, e só ao salvar
//! ele vira o `.lrc` ao lado da música (o caminho que o player e a biblioteca já leem).

use std::path::{Path, PathBuf};

use egui::Ui;

use crate::app::App;
use crate::ui::theme;

/// LRC em revisão.
pub struct LrcDraft {
    pub song: PathBuf,
    pub text: String,
}

/// Resultado da transcrição, entregue pela tarefa de fundo.
pub type Incoming = std::sync::Arc<std::sync::Mutex<Option<Result<LrcDraft, String>>>>;

/// Texto final do `.lrc`: sem espaço sobrando e com quebra de linha no fim.
pub fn final_text(edited: &str) -> String {
    format!("{}\n", edited.trim())
}

/// Grava o `.lrc` ao lado da música.
pub fn save_beside(song: &Path, edited: &str) -> std::io::Result<PathBuf> {
    let target = song.with_extension("lrc");
    crate::paths::write_atomic(&target, final_text(edited).as_bytes())?;
    Ok(target)
}

enum Act {
    Save,
    Discard,
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    let arrived = app.lrc_incoming.lock().unwrap().take();
    match arrived {
        Some(Ok(draft)) => app.lrc_draft = Some(draft),
        Some(Err(e)) => app.toast(e, true),
        None => {}
    }
    let Some(mut draft) = app.lrc_draft.take() else { return };
    let s = crate::ui::i18n::s(app.config.lang);
    let had = draft.song.with_extension("lrc").exists();
    // Id fixo: com id novo a cada quadro o campo de texto perderia o foco.
    #[allow(deprecated)]
    let modal = theme::modal(ctx, egui::Id::new("revisar-lrc")).show(ctx, |ui: &mut Ui| {
        ui.set_width(640.0f32.min(ctx.content_rect().width() - 60.0));
        ui.label(theme::title(s.lrc_title, 19.0));
        if let Some(name) = draft.song.file_name() {
            ui.label(egui::RichText::new(name.to_string_lossy()).color(theme::text_muted()).size(12.0));
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new(s.lrc_review_note).color(theme::text_faint()).size(12.0));
        if had {
            ui.label(egui::RichText::new(s.lrc_overwrite_warn).color(theme::danger()).size(12.0));
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut draft.text)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(16)
                    .desired_width(f32::INFINITY),
            );
        });
        ui.add_space(10.0);
        let mut act = None;
        ui.horizontal(|ui| {
            let filled = !draft.text.trim().is_empty();
            if ui.add_enabled(filled, theme::accent_button(s.lrc_save)).clicked() {
                act = Some(Act::Save);
            }
            if ui.add(theme::ghost_button(s.lrc_discard)).clicked() {
                act = Some(Act::Discard);
            }
            if !filled {
                ui.label(egui::RichText::new(s.lrc_empty).color(theme::text_faint()).size(12.0));
            }
        });
        act
    });
    let close = modal.should_close();
    let act = modal.inner.or(close.then_some(Act::Discard));
    match act {
        Some(Act::Discard) => {}
        Some(Act::Save) => match save_beside(&draft.song, &draft.text) {
            Ok(_) => {
                app.music.forget_lyrics();
                app.toast(s.lrc_saved, false);
            }
            Err(e) => {
                crate::applog::error(&format!("salvar .lrc falhou: {e}"));
                app.toast(format!("{}: {e}", s.lrc_save_failed), true);
                app.lrc_draft = Some(draft);
            }
        },
        None => app.lrc_draft = Some(draft),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_edited_is_what_gets_written_beside_the_song() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("faixa.mp3");
        std::fs::write(&song, b"x").unwrap();
        let edited = "\n[00:01.00]linha corrigida\n[00:05.50]outra\n  ";
        let target = save_beside(&song, edited).unwrap();
        assert_eq!(target, dir.path().join("faixa.lrc"));
        let written = std::fs::read_to_string(&target).unwrap();
        assert_eq!(written, "[00:01.00]linha corrigida\n[00:05.50]outra\n");
        // e é isto que o player lê
        let lines = crate::music::scan::parse_lyrics(&crate::music::scan::read_lyrics(&song).unwrap());
        assert_eq!(lines[0].at_ms, Some(1000));
        assert_eq!(lines[0].text, "linha corrigida");
    }
}
