//! Ficha da música: quem fez, como soa e a qualidade real do arquivo.

use egui::{RichText, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::facts::{Credit, Facts};
use crate::music::mix;
use crate::ui::care_ui::{self, Ask};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::dialog;
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

pub struct Sheet {
    id: i64,
    credits: Vec<Credit>,
    bpm: String,
    key: String,
}

pub fn open(app: &mut App, id: i64) {
    let Some(t) = app.music.track(id) else { return };
    let f = app.music.facts.get(&id);
    let bpm = mix::bpm_of(t, f).round() as i64;
    app.lib.sheet = Some(Sheet {
        id,
        credits: app.music.lib.credits(id),
        bpm: if bpm > 0 { bpm.to_string() } else { String::new() },
        key: f.map(|f| f.sound.key.clone()).unwrap_or_default(),
    });
}

pub fn role_name(role: &str, p: bool) -> String {
    let pt = match role {
        "composer" => "Composição",
        "lyricist" => "Letra",
        "writer" => "Autoria",
        "arranger" => "Arranjo",
        "producer" => "Produção",
        "mix" => "Mixagem",
        "mastering" => "Masterização",
        "engineer" | "recording" | "sound" => "Engenharia de som",
        "vocal" | "lead vocals" | "background vocals" => "Voz",
        "guitar" | "electric guitar" | "acoustic guitar" => "Guitarra e violão",
        "bass" | "bass guitar" | "electric bass guitar" => "Baixo",
        "drums (drum set)" | "drums" => "Bateria",
        "drum machine" => "Bateria eletrônica",
        "percussion" => "Percussão",
        "piano" => "Piano",
        "keyboard" => "Teclado",
        "synthesizer" => "Sintetizador",
        "programming" => "Programação",
        "performer" | "performing orchestra" => "Interpretação",
        "remixer" => "Remix",
        _ => role,
    };
    let name = if p { pt } else { role };
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Cada função com as pessoas dela, na ordem em que apareceram.
fn grouped(list: &[Credit], p: bool) -> Vec<(String, Vec<&str>)> {
    let mut out: Vec<(String, Vec<&str>)> = Vec::new();
    for c in list {
        let role = role_name(&c.role, p);
        match out.iter_mut().find(|x| x.0 == role) {
            Some(x) if !x.1.contains(&c.name.as_str()) => x.1.push(&c.name),
            Some(_) => {}
            None => out.push((role, vec![&c.name])),
        }
    }
    out
}

/// "MP3, 320 kbps, 44,1 kHz".
fn format_line(f: &Facts, p: bool) -> String {
    let mut out = vec![f.codec.clone()];
    if f.kbps > 0 {
        out.push(format!("{} kbps", f.kbps));
    }
    if f.sample_rate > 0 {
        let k = format!("{}", f.sample_rate as f64 / 1000.0);
        out.push(format!("{} kHz", if p { k.replace('.', ",") } else { k }));
    }
    if f.bits > 0 {
        out.push(format!("{} bits", f.bits));
    }
    out.join(", ")
}

/// O que o som mostra, que o formato pode esconder: um arquivo refeito de outro pior
/// perde os agudos e não os recupera.
fn real_quality(f: &Facts, p: bool) -> Option<&'static str> {
    if !f.measured || f.sound.cutoff_hz == 0 {
        return None;
    }
    let lossless = matches!(f.codec.as_str(), "FLAC" | "ALAC" | "WAV" | "AIFF" | "APE");
    Some(match f.sound.cutoff_hz {
        h if h >= 19_000 => tr(p, "Agudos completos", "Full highs"),
        h if h >= 16_500 => tr(p, "Boa: só os agudos mais finos ficaram de fora", "Good: only the finest highs are gone"),
        _ if lossless || f.kbps >= 256 => {
            tr(p, "Agudos cortados: a gravação é antiga ou o arquivo veio de um pior", "Highs cut off: an old recording, or made from a worse file")
        }
        _ => tr(p, "Agudos cortados pela compressão ou pela gravação", "Highs cut by compression or the recording"),
    })
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    let Some(mut s) = app.lib.sheet.take() else { return };
    let p = app.config.lang == Lang::Pt;
    let Some(t) = app.music.track(s.id).cloned() else { return };
    let f = app.music.facts.get(&s.id).cloned().unwrap_or_default();
    let mut look = false;
    let (out, close) = dialog(ctx, "ficha", 520.0, |ui| {
        ui.add(egui::Label::new(theme::title(&t.title, 21.0)).wrap());
        let mut line = vec![widgets::artist_label(&t, p).to_string()];
        line.extend([t.album.clone(), if t.year > 0 { t.year.to_string() } else { String::new() }, t.genre.clone()]);
        line.retain(|x| !x.is_empty());
        ui.add(egui::Label::new(RichText::new(line.join(" · ")).color(theme::text_muted())).wrap());
        let height = (ctx.content_rect().height() - 230.0).clamp(120.0, 460.0);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            ui.add_space(8.0);
            theme::section_label(ui, tr(p, "Som", "Sound"));
            sound(ui, &mut s, &f, p);
            ui.add_space(12.0);
            theme::section_label(ui, tr(p, "Arquivo", "File"));
            if f.seen {
                ui.label(format_line(&f, p));
                if let Some(q) = real_quality(&f, p) {
                    let hz = f.sound.cutoff_hz as f64 / 1000.0;
                    let hz = format!("{hz:.1} kHz");
                    let hz = if p { hz.replace('.', ",") } else { hz };
                    ui.add(egui::Label::new(RichText::new(format!("{q} ({} {hz})", tr(p, "som até", "sound up to"))).color(theme::text_muted())).wrap());
                }
            } else {
                ui.label(RichText::new(tr(p, "Ainda não lido", "Not read yet")).color(theme::text_muted()));
            }
            ui.add_space(12.0);
            theme::section_label(ui, tr(p, "Créditos", "Credits"));
            if s.credits.is_empty() {
                ui.label(RichText::new(tr(p, "Nenhum guardado.", "None saved.")).color(theme::text_muted()));
            }
            for (role, names) in grouped(&s.credits, p) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(role).color(theme::text_muted()));
                    ui.label(names.join(", "));
                });
            }
            ui.add_space(4.0);
            let label = format!("{}  {}", ic::GLOBE, tr(p, "Buscar no MusicBrainz", "Look up on MusicBrainz"));
            look = !t.missing && ui.add(theme::ghost_button(&label)).clicked();
        });
        ui.add_space(6.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add(theme::accent_button(tr(p, "Salvar", "Save"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    if look {
        return care_ui::ask(app, ctx, Ask::Info, vec![s.id]);
    }
    match out.or(close.then_some(false)) {
        Some(true) => {
            let bpm: i64 = s.bpm.trim().parse().unwrap_or(0);
            if bpm != t.bpm && (0..=400).contains(&bpm) {
                app.music.lib.set_bpm(s.id, bpm);
            }
            if s.key != f.sound.key {
                app.music.lib.set_key(s.id, &s.key);
            }
        }
        Some(false) => {}
        None => app.lib.sheet = Some(s),
    }
}

fn sound(ui: &mut Ui, s: &mut Sheet, f: &Facts, p: bool) {
    ui.horizontal_wrapped(|ui| {
        let l = crate::ui::widgets::row_label(ui, "BPM");
        ui.add(egui::TextEdit::singleline(&mut s.bpm).desired_width(48.0).margin(vec2(8.0, 6.0))).labelled_by(l.id);
        let twice = |ui: &mut Ui, label: &str, by: f32, s: &mut Sheet| {
            if let Ok(n) = s.bpm.trim().parse::<f32>() {
                if ui.add(theme::ghost_button(label)).on_hover_text(tr(p, "Corrigir metade ou dobro", "Fix half or double")).clicked() {
                    s.bpm = ((n * by).round() as i64).clamp(1, 400).to_string();
                }
            }
        };
        twice(ui, "÷2", 0.5, s);
        twice(ui, "×2", 2.0, s);
        ui.add_space(10.0);
        crate::ui::widgets::row_label(ui, tr(p, "Tom", "Key"));
        let shown = |k: &str| if k.is_empty() { "?".to_string() } else { format!("{} ({k})", mix::key_name(k, p)) };
        egui::ComboBox::from_id_salt("tom").width(150.0).selected_text(shown(&s.key)).show_ui(ui, |ui| {
            for n in 1..=12 {
                for side in ["A", "B"] {
                    let k = format!("{n}{side}");
                    let label = shown(&k);
                    ui.selectable_value(&mut s.key, k, label);
                }
            }
        });
    });
    if f.measured {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(p, "Energia", "Energy")).color(theme::text_muted()));
            ui.add(egui::ProgressBar::new(f.sound.energy as f32 / 100.0).desired_width(160.0).text(f.sound.energy.to_string()));
        });
    } else {
        let hint = tr(p, "O som ainda não foi medido. Dá para medir em Pendências da biblioteca.", "The sound hasn't been measured yet. You can do it in Library to-dos.");
        ui.add(egui::Label::new(RichText::new(hint).size(13.0).color(theme::text_muted())).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::analysis::Sound;

    #[test]
    fn credits_are_grouped_and_translated() {
        let c = |r: &str, n: &str| Credit { role: r.into(), name: n.into() };
        let list = [c("vocal", "Ana"), c("lead vocals", "Ana"), c("vocal", "Bia"), c("kazoo", "Caio")];
        assert_eq!(grouped(&list, true), [("Voz".into(), vec!["Ana", "Bia"]), ("Kazoo".into(), vec!["Caio"])]);
    }

    #[test]
    fn a_flac_made_from_a_poor_mp3_is_told_apart() {
        let f = |codec: &str, cutoff_hz| Facts { codec: codec.into(), measured: true, sound: Sound { cutoff_hz, ..Default::default() }, ..Default::default() };
        assert!(real_quality(&f("FLAC", 15_800), true).unwrap().contains("arquivo veio de um pior"));
        assert_eq!(real_quality(&f("FLAC", 21_000), true), Some("Agudos completos"));
        assert_eq!(real_quality(&Facts::default(), true), None);
    }
}
