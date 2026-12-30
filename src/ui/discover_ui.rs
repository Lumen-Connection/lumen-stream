//! Redescobrir: rádio por humor, caminho entre duas músicas e a máquina do tempo.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{RichText, Sense, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::history::{self, Month, Period};
use crate::music::import::fold;
use crate::music::library::now_ms;
use crate::music::mix::{self, Mood, MoodSet};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::{dialog, matches};
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::theme;

/// Com menos músicas medidas que isto, a rádio repetiria sempre as mesmas.
const ENOUGH: usize = 12;

#[derive(Default)]
pub struct DiscoverUi {
    pub mood: Option<MoodSet>,
    pub path: Option<PathUi>,
    past: Option<(Instant, Arc<Past>)>,
}

pub struct PathUi {
    from: i64,
    to: Option<i64>,
    query: String,
    steps: usize,
}

#[derive(Default)]
pub struct Past {
    pub months: Vec<Month>,
    pub this_time: Option<(i32, Vec<i64>)>,
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

/// Há músicas medidas que bastem. Numa biblioteca pequena, bastam todas.
fn ready(app: &App) -> bool {
    let here = || app.music.tracks.iter().filter(|t| !t.missing);
    let measured = here().filter(|t| app.music.facts.get(&t.id).is_some_and(|f| f.measured)).count();
    measured > 0 && measured >= ENOUGH.min(here().count())
}

pub fn mood_name(m: Mood, p: bool) -> &'static str {
    match m {
        Mood::Calm => tr(p, "Calma", "Calm"),
        Mood::Focus => tr(p, "Foco", "Focus"),
        Mood::Happy => tr(p, "Animada", "Upbeat"),
        Mood::Workout => tr(p, "Treino", "Workout"),
    }
}

fn mood_icon(m: Mood) -> &'static str {
    match m {
        Mood::Calm => ic::MOON_STARS,
        Mood::Focus => ic::TARGET,
        Mood::Happy => ic::SUN,
        Mood::Workout => ic::BARBELL,
    }
}

/// Rádio por humor numa linha só: as playlists da pessoa continuam à vista.
pub fn mood_row(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    ui.horizontal_wrapped(|ui| {
        crate::ui::widgets::row_label(ui, RichText::new(tr(p, "Rádio por humor", "Mood radio")).color(theme::text_muted()));
        for m in Mood::ALL {
            if ui.add(theme::ghost_button(&format!("{}  {}", mood_icon(m), mood_name(m, p)))).clicked() {
                app.lib.discover.mood = Some(MoodSet::of(m));
            }
        }
    });
}

fn play_mood(app: &mut App, set: MoodSet) {
    let p = pt(app);
    let ids = mix::mood(set, &app.music.tracks, &app.music.facts, now_ms());
    let name = format!("{} {}", tr(p, "Rádio", "Radio"), mood_name(set.mood, p).to_lowercase());
    // A ordem já vem escolhida.
    app.music.queue.set_shuffle(false);
    app.music.play_all(ids, &name);
}

pub fn open_path(app: &mut App, from: i64) {
    app.lib.discover.path = Some(PathUi { from, to: None, query: String::new(), steps: 8 });
}

pub fn render_dialogs(app: &mut App, ctx: &egui::Context) {
    mood_dialog(app, ctx);
    path_dialog(app, ctx);
}

/// Falta medir: diz por quê e oferece. Devolve se clicaram.
fn needs_measuring(app: &App, ui: &mut Ui, p: bool) -> bool {
    let s = tr(p, "Isto usa o som das músicas, que ainda não foi medido. A medida é feita neste computador, sem internet, uns segundos por música.", "This uses how your songs sound, which hasn't been measured yet. It's done on this computer, offline, a few seconds per song.");
    ui.add(egui::Label::new(RichText::new(s).color(theme::text_muted())).wrap());
    if let Some((done, total)) = app.music.jobs.sound.now() {
        ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).text(format!("{done}/{total}")));
        return false;
    }
    ui.add_enabled(app.engine.is_some(), theme::accent_button(tr(p, "Medir a biblioteca", "Measure the library"))).clicked()
}

fn mood_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut set) = app.lib.discover.mood.take() else { return };
    let p = pt(app);
    let ready = ready(app);
    let mut measure = false;
    let (out, close) = dialog(ctx, "humor", 420.0, |ui| {
        ui.label(theme::title(format!("{}: {}", tr(p, "Rádio", "Radio"), mood_name(set.mood, p)), 19.0));
        if !ready {
            measure = needs_measuring(app, ui, p);
        } else {
            let slider = |ui: &mut Ui, v: &mut i64, range: std::ops::RangeInclusive<i64>, name: &str, a: &str, b: &str, number: bool| {
                ui.add_space(4.0);
                let l = ui.label(RichText::new(name).font(theme::bold_id(14.0)));
                ui.spacing_mut().slider_width = ui.available_width() - 60.0;
                ui.add(egui::Slider::new(v, range).show_value(number)).labelled_by(l.id);
                ui.label(RichText::new(format!("{a}  →  {b}")).size(12.0).color(theme::text_muted()));
            };
            slider(ui, &mut set.energy, 0..=100, tr(p, "Energia", "Energy"), tr(p, "suave", "soft"), tr(p, "intensa", "intense"), false);
            slider(ui, &mut set.bpm, 60..=180, tr(p, "Ritmo (BPM)", "Tempo (BPM)"), tr(p, "lento", "slow"), tr(p, "rápido", "fast"), true);
            slider(ui, &mut set.discover, 0..=100, tr(p, "Descoberta", "Discovery"), tr(p, "conhecidas", "familiar"), tr(p, "pouco ouvidas", "rarely played"), false);
        }
        ui.add_space(8.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ready && ui.add(theme::accent_button(&format!("{}  {}", ic::PLAY, tr(p, "Tocar", "Play")))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    if measure {
        crate::ui::care_ui::set_analyze(app, true);
    }
    match out.or(close.then_some(false)) {
        Some(true) => play_mood(app, set),
        Some(false) => {}
        None => app.lib.discover.mood = Some(set),
    }
}

fn path_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut u) = app.lib.discover.path.take() else { return };
    let p = pt(app);
    let known = |app: &App, id: i64| {
        app.music.facts.get(&id).is_some_and(|f| f.measured && app.music.track(id).is_some_and(|t| mix::bpm_of(t, Some(f)) > 0.0))
    };
    let title = |app: &App, id: i64| app.music.track(id).map(|t| t.title.clone()).unwrap_or_default();
    let ready = known(app, u.from) && ready(app);
    let mut measure = false;
    let (out, close) = dialog(ctx, "caminho", 480.0, |ui| {
        ui.label(theme::title(tr(p, "Caminho entre duas músicas", "Path between two songs"), 19.0));
        let from = title(app, u.from);
        let hint = if p { format!("Sai de “{from}” e muda aos poucos até a outra.") } else { format!("Starts at “{from}” and shifts bit by bit to the other.") };
        ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
        if !ready {
            measure = needs_measuring(app, ui, p);
        } else {
            ui.add(egui::TextEdit::singleline(&mut u.query).hint_text(tr(p, "Chegar em qual música?", "Arrive at which song?")).desired_width(f32::INFINITY).margin(vec2(12.0, 9.0)));
            let q = fold(&u.query);
            let hits: Vec<_> = match u.to {
                Some(id) if q.is_empty() => vec![id],
                _ if q.is_empty() => Vec::new(),
                _ => app.music.tracks.iter().filter(|t| t.id != u.from && !t.missing && matches(t, &q) && known(app, t.id)).take(6).map(|t| t.id).collect(),
            };
            for id in &hits {
                let line = app.music.track(*id).map(widgets::track_line).unwrap_or_default();
                if ui.add(theme::choice(line, u.to == Some(*id)).truncate()).clicked() {
                    u.to = Some(*id);
                    u.query.clear();
                }
            }
            if hits.is_empty() && !q.is_empty() {
                ui.label(RichText::new(tr(p, "Nenhuma música medida com esse nome.", "No measured song by that name.")).color(theme::text_muted()));
            }
            ui.add_space(4.0);
            let l = ui.label(tr(p, "Músicas no meio", "Songs in between"));
            ui.add(egui::Slider::new(&mut u.steps, 3..=25)).labelled_by(l.id);
        }
        ui.add_space(8.0);
        let mut out = None;
        ui.horizontal_wrapped(|ui| {
            if ready {
                let go = |s: &str| theme::accent_button(s);
                if ui.add_enabled(u.to.is_some(), go(&format!("{}  {}", ic::PLAY, tr(p, "Tocar", "Play")))).clicked() {
                    out = Some(Some(true));
                }
                if ui.add_enabled(u.to.is_some(), theme::ghost_button(tr(p, "Salvar como playlist", "Save as playlist"))).clicked() {
                    out = Some(Some(false));
                }
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(None);
            }
        });
        out
    });
    if measure {
        crate::ui::care_ui::set_analyze(app, true);
    }
    match out.or(close.then_some(None)) {
        Some(Some(play)) => {
            let Some(to) = u.to else { return };
            let Some(ids) = mix::path(u.from, to, u.steps, &app.music.tracks, &app.music.facts) else { return };
            let name = format!("{} → {}", title(app, u.from), title(app, to));
            if play {
                app.music.queue.set_shuffle(false);
                app.music.play_all(ids, &name);
            } else {
                app.lib.new_playlist = Some((name, ids));
            }
        }
        Some(None) => {}
        None => app.lib.discover.path = Some(u),
    }
}

// --------------------------------------------------------- máquina do tempo

/// O histórico inteiro, relido de vez em quando.
pub fn past(app: &mut App) -> Arc<Past> {
    if let Some((at, p)) = &app.lib.discover.past {
        if at.elapsed() < Duration::from_secs(60) {
            return p.clone();
        }
    }
    let now = now_ms();
    let rows = app.music.lib.plays_between(0, now + 1);
    let here = |ids: Vec<i64>| -> Vec<i64> { ids.into_iter().filter(|i| app.music.track(*i).is_some_and(|t| !t.missing)).collect() };
    let mut months = history::months(&rows, now);
    for m in &mut months {
        m.tracks = here(std::mem::take(&mut m.tracks));
    }
    months.retain(|m| !m.tracks.is_empty());
    let this_time = history::this_time(&rows, now).map(|(y, ids)| (y, here(ids))).filter(|x| !x.1.is_empty());
    let p = Arc::new(Past { months, this_time });
    app.lib.discover.past = Some((Instant::now(), p.clone()));
    p
}

/// Os meses passados, cada um com a capa da mais ouvida e pronto para tocar.
pub fn time_machine(app: &mut App, ui: &mut Ui, name: impl Fn(Period) -> String) {
    let p = pt(app);
    let past = past(app);
    if past.months.is_empty() {
        return;
    }
    ui.add_space(24.0);
    ui.label(theme::title(tr(p, "Máquina do tempo", "Time machine"), 18.0));
    ui.label(RichText::new(tr(p, "Volte a um mês e ouça o que tocava nele.", "Go back to a month and hear what you played then.")).color(theme::text_muted()));
    ui.add_space(8.0);
    let mut left: &[Month] = &past.months[..past.months.len().min(24)];
    while !left.is_empty() {
        widgets::card_row(ui, 150.0, |ui, cols, w| {
            let (now, rest) = left.split_at(cols.min(left.len()));
            left = rest;
            for m in now {
                let Some(first) = app.music.track(m.tracks[0]) else { continue };
                let cover = CoverRef::track(first);
                let title = name(m.period);
                let c = widgets::cover_card(ui, &mut app.music.covers, w, &cover, &title, &widgets::summary(p, m.tracks.len(), 0));
                if c.play {
                    app.music.play_all(m.tracks.clone(), &title);
                } else if c.open {
                    app.recap.period = Some(m.period);
                }
            }
        });
    }
}

/// "Nesta época, em 2025", no Início.
pub fn this_time_banner(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let past = past(app);
    let Some((year, ids)) = &past.this_time else { return };
    let title = if p { format!("Nesta época, em {year}") } else { format!("Around this time in {year}") };
    ui.add_space(16.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            for id in ids.iter().take(3) {
                let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                if let Some(cover) = app.music.track(*id).map(CoverRef::track) {
                    widgets::paint_cover(ui, &mut app.music.covers, rect, theme::radius::SM, &cover);
                }
            }
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new(format!("{}  {title}", ic::CLOCK_COUNTER_CLOCKWISE)).font(theme::bold_id(14.0))).truncate());
                if ui.add(theme::ghost_button(tr(p, "Ouvir de novo", "Play again"))).clicked() {
                    app.music.play_all(ids.clone(), &title);
                }
            });
        });
    });
}
