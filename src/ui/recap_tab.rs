//! Retrospectiva: o que foi ouvido num mês ou num ano, e um cartão para salvar
//! como imagem. Tudo sai do histórico local; nada é enviado.
//!
//! O fio entre a tela e o cartão é o ritmo do período: uma barra por dia (ou por
//! mês), como um equalizador de quando se ouviu.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, TimeZone};
use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Rect, RichText, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::music::covers::Covers;
use crate::music::history::{Period, Recap, rhythm, summarize};
use crate::music::library::now_ms;
use crate::ui::i18n::Lang;
use crate::ui::shot::{self, Shot, Took};
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::{palettes, theme};

/// O cartão é desenhado nestas medidas e escalado para caber onde for.
const CARD_W: f32 = 480.0;
const CARD_H: f32 = 640.0;
/// Largura a partir da qual músicas e artistas ficam lado a lado.
const SIDE_BY_SIDE: f32 = 820.0;
/// Quantos artistas e álbuns acompanham as músicas.
const SIDE_ROWS: usize = 5;
/// De quanto em quanto tempo o histórico é relido com a tela aberta.
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct RecapUi {
    /// `None` acompanha o mês de agora.
    pub period: Option<Period>,
    cache: Option<(Period, Instant, Arc<Data>)>,
    export: Option<(Style, Shot)>,
}

/// O que a tela mostra de um período.
struct Data {
    recap: Recap,
    rhythm: Vec<i64>,
}

/// O que vira imagem.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Card,
    Festival,
}

#[cfg(test)]
impl RecapUi {
    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }
}

fn load(app: &App, period: Period) -> Data {
    let (from, to) = period.bounds();
    let rows = app.music.lib.plays_between(from, to);
    Data { recap: summarize(&rows), rhythm: rhythm(&rows, period) }
}

fn data_of(app: &mut App, period: Period) -> Arc<Data> {
    if let Some((p, at, data)) = &app.recap.cache {
        if *p == period && at.elapsed() < REFRESH {
            return data.clone();
        }
    }
    let data = Arc::new(load(app, period));
    app.recap.cache = Some((period, Instant::now(), data.clone()));
    data
}

// ------------------------------------------------------------------ textos

fn month_name(month: u32, pt: bool) -> &'static str {
    const PT: [&str; 12] = [
        "Janeiro", "Fevereiro", "Março", "Abril", "Maio", "Junho", "Julho", "Agosto", "Setembro",
        "Outubro", "Novembro", "Dezembro",
    ];
    const EN: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let i = (month.clamp(1, 12) - 1) as usize;
    if pt { PT[i] } else { EN[i] }
}

fn period_name(period: Period, pt: bool) -> String {
    match period {
        Period::Year { year } => year.to_string(),
        Period::Month { year, month } => format!("{} {year}", month_name(month, pt)),
    }
}

/// "em dezembro", "in 2026".
fn in_period(period: Period, pt: bool) -> String {
    let what = match period {
        Period::Month { month, .. } if pt => month_name(month, pt).to_lowercase(),
        Period::Month { month, .. } => month_name(month, pt).to_string(),
        Period::Year { year } => year.to_string(),
    };
    format!("{} {what}", if pt { "em" } else { "in" })
}

/// Nome de uma barra do ritmo: o dia no mês, o mês no ano.
fn slot_name(period: Period, i: usize, pt: bool) -> String {
    match period {
        Period::Month { month, .. } if pt => format!("{} de {}", i + 1, month_name(month, pt).to_lowercase()),
        Period::Month { month, .. } => format!("{} {}", month_name(month, pt), i + 1),
        Period::Year { .. } => month_name(i as u32 + 1, pt).to_string(),
    }
}

/// "48 min", "12 h 05 min" ou "< 1 min".
fn listened(ms: i64) -> String {
    if ms > 0 && ms < 60_000 {
        return "< 1 min".into();
    }
    let min = ms.max(0) / 60_000;
    match min / 60 {
        0 => format!("{min} min"),
        h => format!("{h} h {:02} min", min % 60),
    }
}

/// Reproduções, músicas e artistas, cada número com o seu nome.
fn counts(r: &Recap, pt: bool) -> [(i64, &'static str); 3] {
    let pick = |n: i64, words: [&'static str; 4]| {
        let [one_pt, many_pt, one_en, many_en] = words;
        let word = match (pt, n) {
            (true, 1) => one_pt,
            (true, _) => many_pt,
            (false, 1) => one_en,
            (false, _) => many_en,
        };
        (n, word)
    };
    [
        pick(r.plays, ["reprodução", "reproduções", "play", "plays"]),
        pick(r.songs as i64, ["música", "músicas", "song", "songs"]),
        pick(r.artist_count as i64, ["artista", "artistas", "artist", "artists"]),
    ]
}

/// Diz desde quando se conta, quando o período começou antes de o histórico
/// existir: sem isto, um total pequeno pareceria errado.
fn since_text(app: &App, period: Period, p: bool) -> Option<String> {
    let first = app.music.lib.first_play_at()?;
    let (from, to) = period.bounds();
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    if first < from + DAY_MS || first >= to {
        return None;
    }
    let d = Local.timestamp_millis_opt(first).earliest()?;
    Some(if p {
        format!("Contando desde {:02}/{:02}/{}", d.day(), d.month(), d.year())
    } else {
        format!("Counting since {} {}, {}", month_name(d.month(), false), d.day(), d.year())
    })
}

// -------------------------------------------------------------------- tela

pub fn render(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    theme::page_header(
        ui,
        tr(p, "Retrospectiva", "Recap"),
        if app.config.sync_history {
            tr(p, "O que você ouviu, neste computador e no celular pareado.", "What you listened to, on this computer and your paired phone.")
        } else {
            tr(p, "O que você ouviu, guardado só neste computador.", "What you listened to, kept on this computer only.")
        },
    );
    ui.add_space(12.0);
    let now = Period::month_of(now_ms());
    let period = app.recap.period.unwrap_or(now);
    let data = data_of(app, period);
    toolbar(app, ui, period, now, data.recap.plays > 0, p);
    ui.add_space(16.0);

    if data.recap.plays == 0 && data.recap.ms == 0 {
        silent(app, ui, &data, period, p);
    } else {
        hero(app, ui, &data, period, p);
        ui.add_space(24.0);
        if data.recap.plays > 0 {
            rankings(app, ui, &data.recap, p);
        } else {
            not_counted(app, ui, p);
        }
    }
    crate::ui::discover_ui::time_machine(app, ui, |m| period_name(m, p));
    export(app, ctx, &data, period, p);
}

/// Mês ou ano, as setas e, havendo o que mostrar, o botão de salvar.
fn toolbar(app: &mut App, ui: &mut Ui, period: Period, now: Period, can_save: bool, p: bool) {
    let yearly = matches!(period, Period::Year { .. });
    ui.horizontal_wrapped(|ui| {
        if ui.add(theme::choice(tr(p, "Mês", "Month"), !yearly)).clicked() && yearly {
            // Do ano escolhido, o mês de agora; de um ano passado, dezembro.
            let month = match now {
                Period::Month { year, month } if year == period.year() => month,
                _ => 12,
            };
            app.recap.period = Some(Period::Month { year: period.year(), month });
        }
        if ui.add(theme::choice(tr(p, "Ano", "Year"), yearly)).clicked() && !yearly {
            app.recap.period = Some(Period::Year { year: period.year() });
        }
        ui.add_space(10.0);
        if theme::icon_button(ui, ic::CARET_LEFT, 18.0, false, tr(p, "Período anterior", "Previous period")).clicked() {
            app.recap.period = Some(period.step(-1));
        }
        ui.label(RichText::new(period_name(period, p)).font(theme::bold_id(15.0)));
        let last = if yearly { Period::Year { year: now.year() } } else { now };
        ui.add_enabled_ui(period.bounds().0 < last.bounds().0, |ui| {
            if theme::icon_button(ui, ic::CARET_RIGHT, 18.0, false, tr(p, "Próximo período", "Next period")).clicked() {
                app.recap.period = Some(period.step(1));
            }
        });

        if can_save {
            let label = format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr(p, "Salvar como PNG", "Save as PNG"));
            let poster = format!("{}  {}", ic::TICKET, tr(p, "Cartaz de festival", "Festival poster"));
            let mut style = None;
            let mut buttons = |ui: &mut Ui| {
                if ui.add(theme::accent_button(&label)).clicked() {
                    style = Some(Style::Card);
                }
                if ui.add(theme::ghost_button(&poster)).clicked() {
                    style = Some(Style::Festival);
                }
            };
            if ui.available_width() >= 370.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), &mut buttons);
            } else {
                ui.end_row();
                buttons(ui);
            }
            if let Some(style) = style {
                app.recap.export = Some((style, Shot::new()));
            }
        }
    });
}

/// O tempo ouvido em destaque, os totais e o ritmo do período.
fn hero(app: &App, ui: &mut Ui, data: &Data, period: Period, p: bool) {
    let ground = palettes::mix(theme::bg_card(), theme::accent(), 0.13);
    egui::Frame::NONE
        .fill(ground)
        .corner_radius(CornerRadius::same(theme::card_rounding()))
        .inner_margin(egui::Margin::same(24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let r = &data.recap;
            let since = since_text(app, period, p);
            let size = if theme::is_narrow(ui) { 40.0 } else { 58.0 };
            let headline = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(listened(r.ms)).font(theme::bold_id(size)).color(theme::text()));
                let what = tr(p, "de música", "of music");
                ui.label(RichText::new(format!("{what} {}", in_period(period, p))).color(theme::text_muted()).size(16.0));
                if let Some(since) = &since {
                    ui.add_space(4.0);
                    ui.label(RichText::new(since).color(theme::text_muted()).size(12.5));
                }
            };
            // Lado a lado só se couber: a largura do texto muda com a fonte do tema.
            let wide = |text: String, font: FontId| ui.painter().layout_no_wrap(text, font, theme::text()).size().x;
            let totals: f32 = counts(r, p)
                .into_iter()
                .map(|(n, word)| {
                    wide(n.to_string(), theme::bold_id(28.0)).max(wide(word.into(), FontId::proportional(13.0))) + 32.0
                })
                .sum();
            if wide(listened(r.ms), theme::bold_id(size)) + totals <= ui.available_width() {
                ui.horizontal_top(|ui| {
                    ui.vertical(headline);
                    if r.plays > 0 {
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.x = 32.0;
                            for (n, word) in counts(r, p).into_iter().rev() {
                                stat(ui, n, word);
                            }
                        });
                    }
                });
            } else {
                ui.vertical(headline);
                if r.plays > 0 {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        for (n, word) in counts(r, p) {
                            stat(ui, n, word);
                        }
                    });
                }
            }
            ui.add_space(20.0);
            rhythm_strip(ui, data, period, ground, p);
        });
}

/// Um número com o nome embaixo. Pintado à mão: assim serve tanto da esquerda
/// para a direita como ao contrário.
fn stat(ui: &mut Ui, n: i64, word: &str) {
    let number = ui.painter().layout_no_wrap(n.to_string(), theme::bold_id(28.0), theme::text());
    let name = ui.painter().layout_no_wrap(word.to_string(), FontId::proportional(13.0), theme::text_muted());
    let size = vec2(number.size().x.max(name.size().x), number.size().y + name.size().y);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let below = rect.min + vec2(0.0, number.size().y);
    ui.painter().galley(rect.min, number, theme::text());
    ui.painter().galley(below, name, theme::text_muted());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{n} {word}")));
}

/// Barra cheia vale ao menos isto: um minuto sozinho não pode encher o quadro.
fn full_bar(period: Period) -> i64 {
    match period {
        Period::Month { .. } => 30 * 60_000,
        Period::Year { .. } => 4 * 60 * 60_000,
    }
}

fn paint_rhythm(painter: &Painter, rect: Rect, values: &[i64], period: Period, ground: Color32) {
    let step = rect.width() / values.len().max(1) as f32;
    let gap = (step * 0.3).clamp(1.0, 10.0);
    let top = values.iter().copied().max().unwrap_or(0);
    let full = top.max(full_bar(period)) as f32;
    let today = period.slot_of(now_ms());
    let round = CornerRadius::same(((step - gap) / 2.0).clamp(0.0, 4.0) as u8);
    for (i, &v) in values.iter().enumerate() {
        let (height, color) = if v > 0 {
            let height = (v as f32 / full * rect.height()).max(6.0);
            let color = if v == top { theme::accent() } else { palettes::mix(ground, theme::accent(), 0.65) };
            (height, color)
        } else {
            // O que ainda não chegou fica quase apagado.
            let ahead = today.is_some_and(|t| i > t);
            (3.0, palettes::mix(ground, theme::text_muted(), if ahead { 0.14 } else { 0.38 }))
        };
        let x = rect.left() + i as f32 * step;
        let bar = Rect::from_min_max(pos2(x + gap / 2.0, rect.bottom() - height), pos2(x + step - gap / 2.0, rect.bottom()));
        painter.rect_filled(bar, round, color);
    }
}

/// A barra mais alta, quando há mais de uma para comparar.
fn busiest(values: &[i64]) -> Option<(usize, i64)> {
    if values.iter().filter(|v| **v > 0).count() < 2 {
        return None;
    }
    values.iter().copied().enumerate().max_by_key(|(_, v)| *v)
}

/// As barras com os dias (ou meses) embaixo, o valor de cada uma ao passar o
/// mouse e qual foi a maior.
fn rhythm_strip(ui: &mut Ui, data: &Data, period: Period, ground: Color32, p: bool) {
    const BARS: f32 = 88.0;
    const AXIS: f32 = 20.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), BARS + AXIS), Sense::hover());
    let slots = data.rhythm.len().max(1);
    let step = rect.width() / slots as f32;
    let bars = Rect::from_min_size(rect.min, vec2(rect.width(), BARS));
    paint_rhythm(ui.painter(), bars, &data.rhythm, period, ground);

    let marks: Vec<(usize, String)> = match period {
        Period::Month { .. } => {
            [1, 8, 15, 22, 29].into_iter().filter(|d| *d <= slots).map(|d| (d - 1, d.to_string())).collect()
        }
        Period::Year { .. } => {
            let letters = if step >= 30.0 { 3 } else { 1 };
            (0..slots).map(|i| (i, month_name(i as u32 + 1, p).chars().take(letters).collect())).collect()
        }
    };
    for (i, mark) in marks {
        let x = rect.left() + (i as f32 + 0.5) * step;
        let at = pos2(x, bars.bottom() + 6.0);
        ui.painter().text(at, Align2::CENTER_TOP, mark, FontId::proportional(11.5), theme::text_muted());
    }
    if let Some(at) = resp.hover_pos() {
        let i = (((at.x - rect.left()) / step).max(0.0) as usize).min(slots - 1);
        let ms = data.rhythm.get(i).copied().unwrap_or(0);
        resp.on_hover_text_at_pointer(format!("{}: {}", slot_name(period, i, p), listened(ms)));
    }

    if let Some((i, ms)) = busiest(&data.rhythm) {
        let what = match period {
            Period::Month { .. } => tr(p, "Dia mais ouvido", "Busiest day"),
            Period::Year { .. } => tr(p, "Mês mais ouvido", "Busiest month"),
        };
        let text = format!("{what}: {}, {}", slot_name(period, i, p), listened(ms));
        ui.label(RichText::new(text).color(theme::text_muted()).size(13.0));
    }
}

/// Período sem nada: as barras vazias mostram o que vai se preencher, e há um
/// jeito de começar.
fn silent(app: &mut App, ui: &mut Ui, data: &Data, period: Period, p: bool) {
    theme::card_frame().inner_margin(egui::Margin::same(24)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        paint_rhythm(ui.painter(), rect, &data.rhythm, period, theme::bg_card());
        ui.add_space(18.0);
        let heading = format!("{} {}", tr(p, "Nada ouvido", "Nothing played"), in_period(period, p));
        ui.add(egui::Label::new(theme::title(heading, 22.0)).wrap());
        let hint = tr(p, "O que tocar no Volumen passa a contar aqui.", "What you play in Volumen starts counting here.");
        ui.label(RichText::new(hint).color(theme::text_muted()));
        if period.slot_of(now_ms()).is_some() {
            ui.add_space(8.0);
            shuffle_button(app, ui, p);
        }
    });
}

/// Houve tempo de escuta, mas nenhuma música tocou o bastante para contar.
fn not_counted(app: &mut App, ui: &mut Ui, p: bool) {
    theme::card_frame().inner_margin(egui::Margin::same(24)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title(tr(p, "Nenhuma música contou ainda", "No song has counted yet"), 18.0));
        let rule = tr(
            p,
            "Uma música entra na lista depois de tocar 30 segundos, ou metade dela se durar menos de um minuto.",
            "A song joins the list after playing for 30 seconds, or half of it if it lasts under a minute.",
        );
        ui.label(RichText::new(rule).color(theme::text_muted()));
        ui.add_space(8.0);
        shuffle_button(app, ui, p);
    });
}

fn shuffle_button(app: &mut App, ui: &mut Ui, p: bool) {
    if app.music.tracks.iter().all(|t| t.missing) {
        return;
    }
    let label = format!("{}  {}", ic::SHUFFLE, tr(p, "Tocar no aleatório", "Shuffle my library"));
    if ui.add(theme::accent_button(&label)).clicked() {
        let ids = app.music.tracks.iter().filter(|t| !t.missing).map(|t| t.id).collect();
        app.music.shuffle_all(ids, tr(p, "Biblioteca", "Library"));
    }
}

// ----------------------------------------------------------------- listas

/// Capa da faixa ou, se ela saiu da biblioteca, um degradê na cor de destaque.
fn cover_of(app: &App, track: i64) -> CoverRef {
    app.music.track(track).map(CoverRef::track).unwrap_or_else(|| {
        let a = theme::accent();
        CoverRef { art: None, colors: (a, palettes::mix(a, Color32::BLACK, 0.45)), icon: ic::MUSIC_NOTE, round: false }
    })
}

fn rankings(app: &mut App, ui: &mut Ui, r: &Recap, p: bool) {
    let mut play = None;
    let width = ui.available_width();
    let side = !r.artists.is_empty() || !r.albums.is_empty();
    if width >= SIDE_BY_SIDE {
        const GAP: f32 = 16.0;
        let left = ((width - GAP) * 0.6).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            panel(ui, left, |ui| songs(app, ui, r, p, &mut play));
            if side {
                panel(ui, width - left - GAP, |ui| artists_and_albums(app, ui, r, p, &mut play));
            }
        });
    } else {
        panel(ui, width, |ui| songs(app, ui, r, p, &mut play));
        if side {
            ui.add_space(16.0);
            panel(ui, width, |ui| artists_and_albums(app, ui, r, p, &mut play));
        }
    }
    // Clicar toca a faixa (ou a última ouvida do artista ou álbum), se ainda existe.
    if let Some(id) = play.filter(|id| app.music.track(*id).is_some()) {
        let ids = app.music.tracks.iter().map(|t| t.id).collect();
        app.music.play(id, ids, tr(p, "Biblioteca", "Library"));
    }
}

/// Fundo sólido de uma lista, com `width` no total: solta sobre o wallpaper de
/// um tema, ela se perderia na imagem.
fn panel(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    const PAD: i8 = 12;
    theme::card_frame().inner_margin(egui::Margin::same(PAD)).show(ui, |ui| {
        ui.vertical(|ui| {
            // A borda de um ponto de cada lado também conta.
            ui.set_width(width - 2.0 * f32::from(PAD) - 2.0);
            add(ui);
        });
    });
}

fn songs(app: &mut App, ui: &mut Ui, r: &Recap, p: bool, play: &mut Option<i64>) {
    ui.label(theme::title(tr(p, "Músicas mais ouvidas", "Most played songs"), 18.0));
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let unknown = tr(p, "Artista desconhecido", "Unknown artist");
    let best = r.tracks.first().map_or(1, |t| t.plays).max(1);
    for (i, t) in r.tracks.iter().enumerate() {
        let entry = Entry {
            rank: i + 1,
            name: &t.name,
            sub: if t.artist.is_empty() { unknown } else { &t.artist },
            plays: t.plays,
            ms: t.ms,
            share: Some(t.plays as f32 / best as f32),
            round: false,
            big: i == 0,
        };
        let cover = cover_of(app, t.track);
        if entry_row(app, ui, &cover, entry).clicked() {
            *play = Some(t.track);
        }
    }
}

fn artists_and_albums(app: &mut App, ui: &mut Ui, r: &Recap, p: bool, play: &mut Option<i64>) {
    let various = tr(p, "Vários artistas", "Various artists");
    let groups = [
        (tr(p, "Artistas", "Artists"), &r.artists, true),
        (tr(p, "Álbuns", "Albums"), &r.albums, false),
    ];
    for (n, (heading, list, artists)) in groups.into_iter().filter(|g| !g.1.is_empty()).enumerate() {
        if n > 0 {
            ui.add_space(18.0);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(theme::title(heading, 18.0));
        ui.add_space(4.0);
        for (i, t) in list.iter().take(SIDE_ROWS).enumerate() {
            let sub = match artists {
                true => "",
                false if t.artist.is_empty() => various,
                false => &t.artist,
            };
            let entry =
                Entry { rank: i + 1, name: &t.name, sub, plays: t.plays, ms: t.ms, share: None, round: artists, big: false };
            let cover = cover_of(app, t.track);
            if entry_row(app, ui, &cover, entry).clicked() {
                *play = Some(t.track);
            }
        }
    }
}

/// Uma linha de lista.
struct Entry<'a> {
    rank: usize,
    name: &'a str,
    sub: &'a str,
    plays: i64,
    ms: i64,
    /// Parte das reproduções em relação à primeira, para a barrinha.
    share: Option<f32>,
    round: bool,
    /// A primeira colocada ganha mais espaço.
    big: bool,
}

fn entry_row(app: &mut App, ui: &mut Ui, cover: &CoverRef, e: Entry) -> egui::Response {
    let (height, side) = if e.big { (96.0, 80.0) } else { (52.0, 40.0) };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().clone();
        if resp.hovered() || resp.has_focus() {
            painter.rect_filled(rect, CornerRadius::same(theme::widget_rounding()), theme::bg_card_hover());
        }
        let cy = rect.center().y;
        let rank_font = theme::bold_id(if e.big { 18.0 } else { 13.0 });
        let rank_at = pos2(rect.left() + 14.0, cy);
        painter.text(rank_at, Align2::CENTER_CENTER, e.rank.to_string(), rank_font, theme::text_muted());
        let art = Rect::from_center_size(pos2(rect.left() + 32.0 + side / 2.0, cy), vec2(side, side));
        let rounding = match (e.round, e.big) {
            (true, _) => (side / 2.0) as u8,
            (false, true) => 10,
            (false, false) => 6,
        };
        widgets::paint_cover(ui, &mut app.music.covers, art, rounding, cover);

        let edge = rect.right() - 12.0;
        let count_font = theme::bold_id(if e.big { 24.0 } else { 14.0 });
        let count = format!("{}×", e.plays);
        let count = painter.text(pos2(edge, cy), Align2::RIGHT_BOTTOM, count, count_font, theme::text());
        let time = FontId::proportional(12.0);
        let time = painter.text(pos2(edge, cy + 1.0), Align2::RIGHT_TOP, listened(e.ms), time, theme::text_muted());
        let mut right = count.left().min(time.left()) - 14.0;
        if let Some(share) = e.share.filter(|_| rect.width() >= 500.0) {
            const METER: f32 = 112.0;
            let track = Rect::from_min_size(pos2(right - METER, cy - 2.0), vec2(METER, 4.0));
            painter.rect_filled(track, 2, palettes::mix(theme::bg_card(), theme::text_muted(), 0.22));
            let fill = vec2((METER * share).max(4.0), 4.0);
            painter.rect_filled(Rect::from_min_size(track.min, fill), 2, theme::accent());
            right = track.left() - 14.0;
        }

        let x = art.right() + 14.0;
        let name_font = theme::bold_id(if e.big { 21.0 } else { 14.0 });
        let name = theme::elided(&painter, e.name, name_font, theme::text(), right - x);
        if e.sub.is_empty() {
            painter.galley(pos2(x, cy - name.size().y / 2.0), name, theme::text());
        } else {
            painter.galley(pos2(x, cy - name.size().y), name, theme::text());
            let sub_font = FontId::proportional(if e.big { 14.0 } else { 12.0 });
            let sub = theme::elided(&painter, e.sub, sub_font, theme::text_muted(), right - x);
            painter.galley(pos2(x, cy + 1.0), sub, theme::text_muted());
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, e.name));
    resp
}

// ------------------------------------------------------------------ cartão

/// Desenha o cartão inteiro dentro de `rect`, que tem a proporção dele. `art`
/// traz as capas das primeiras músicas, na ordem.
fn paint_card(ui: &Ui, covers: &mut Covers, rect: Rect, data: &Data, art: &[CoverRef], period: Period, p: bool) {
    let s = rect.width() / CARD_W;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let square = |x: f32, y: f32, side: f32| Rect::from_min_size(at(x, y), vec2(side, side) * s);
    let painter = ui.painter();
    let r = &data.recap;
    let ground = theme::bg_card();
    let top = palettes::mix(ground, theme::accent(), 0.16);
    painter.rect_filled(rect, CornerRadius::ZERO, ground);
    painter.rect_filled(Rect::from_min_max(rect.min, at(CARD_W, 262.0)), CornerRadius::ZERO, top);

    let line = |x: f32, y: f32, w: f32, text: &str, font: FontId, color: Color32| {
        let g = theme::elided(painter, text, font, color, w * s);
        painter.galley(at(x, y), g, color);
    };
    let end = |x: f32, y: f32, text: String, font: FontId| {
        painter.text(at(x, y), Align2::RIGHT_TOP, text, font, theme::text());
    };
    let bold = |size: f32| theme::bold_id(size * s);
    let plain = |size: f32| FontId::proportional(size * s);
    let (fg, soft) = (theme::text(), theme::text_muted());

    line(32.0, 26.0, 200.0, brand!(), bold(17.0), soft);
    end(448.0, 26.0, period_name(period, p), bold(17.0));
    line(32.0, 54.0, 416.0, &listened(r.ms), bold(56.0), fg);
    line(32.0, 126.0, 416.0, &format!("{} {}", tr(p, "de música", "of music"), in_period(period, p)), plain(15.0), soft);
    for (i, (n, word)) in counts(r, p).into_iter().enumerate() {
        let x = 32.0 + i as f32 * 140.0;
        line(x, 154.0, 130.0, &n.to_string(), bold(22.0), fg);
        line(x, 183.0, 130.0, word, plain(12.0), soft);
    }
    paint_rhythm(painter, Rect::from_min_max(at(32.0, 208.0), at(448.0, 244.0)), &data.rhythm, period, top);

    if let (Some(first), Some(cover)) = (r.tracks.first(), art.first()) {
        widgets::paint_cover(ui, covers, square(32.0, 284.0, 112.0), (8.0 * s) as u8, cover);
        line(164.0, 288.0, 284.0, tr(p, "Mais ouvida", "Most played"), plain(13.0), soft);
        line(164.0, 308.0, 284.0, &first.name, bold(22.0), fg);
        line(164.0, 340.0, 284.0, &first.artist, plain(15.0), soft);
        let [(n, word), ..] = counts(&Recap { plays: first.plays, ..Default::default() }, p);
        line(164.0, 368.0, 284.0, &format!("{n} {word}"), bold(15.0), theme::accent_text());
    }
    for (i, (t, cover)) in r.tracks.iter().zip(art).enumerate().skip(1) {
        let y = 418.0 + (i - 1) as f32 * 38.0;
        line(32.0, y + 6.0, 16.0, &(i + 1).to_string(), bold(14.0), soft);
        widgets::paint_cover(ui, covers, square(54.0, y, 32.0), (4.0 * s) as u8, cover);
        line(98.0, y - 1.0, 290.0, &t.name, bold(14.0), fg);
        line(98.0, y + 17.0, 290.0, &t.artist, plain(11.5), soft);
        end(448.0, y + 7.0, format!("{}×", t.plays), bold(14.0));
    }

    for (x, label, list) in [(32.0, tr(p, "Artista", "Artist"), &r.artists), (252.0, tr(p, "Álbum", "Album"), &r.albums)] {
        if let Some(first) = list.first() {
            line(x, 580.0, 196.0, label, plain(12.0), soft);
            line(x, 597.0, 196.0, &first.name, bold(16.0), fg);
        }
    }
}

/// Cartaz de festival: o período é o festival, e os artistas são as atrações, na
/// ordem e no tamanho do quanto tocaram.
fn paint_festival(ui: &Ui, rect: Rect, data: &Data, period: Period, p: bool) {
    let s = rect.width() / CARD_W;
    let painter = ui.painter().with_clip_rect(rect);
    let accent = theme::accent();
    let sky = palettes::mix(theme::bg_card(), accent, 0.10);
    let dusk = palettes::mix(theme::bg_card(), accent, 0.55);
    let mut m = egui::Mesh::default();
    for (at, c) in [(rect.left_top(), sky), (rect.right_top(), sky), (rect.right_bottom(), dusk), (rect.left_bottom(), dusk)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(m);
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    // O sol atrás do nome, e o palco: o ritmo do período como equalizador no chão.
    painter.circle_filled(at(CARD_W / 2.0, 150.0), 112.0 * s, palettes::mix(sky, accent, 0.30));
    paint_rhythm(&painter, Rect::from_min_max(at(0.0, 548.0), at(CARD_W, CARD_H)), &data.rhythm, period, dusk);

    let (fg, soft) = (theme::text(), theme::text_muted());
    let center = |y: f32, text: &str, size: f32, color: Color32| -> f32 {
        // Encolhe até caber; um nome enorme não vira reticências.
        let mut size = size;
        loop {
            let g = painter.layout_no_wrap(text.to_string(), theme::bold_id(size * s), color);
            if g.size().x <= (CARD_W - 48.0) * s || size <= 9.0 {
                let h = g.size().y / s;
                painter.galley(pos2(rect.center().x - g.size().x / 2.0, at(0.0, y).y), g, color);
                return h;
            }
            size -= 1.0;
        }
    };
    let r = &data.recap;
    center(40.0, &format!("{} {}", brand!(), tr(p, "apresenta", "presents")), 13.0, soft);
    center(62.0, "FESTIVAL", 20.0, theme::accent_text());
    let name = period_name(period, p).to_uppercase();
    center(88.0, &name, 54.0, fg);
    let [(songs, songs_word), (artists, artists_word)] = [counts(r, p)[1], counts(r, p)[2]];
    center(158.0, &format!("{} · {songs} {songs_word} · {artists} {artists_word}", listened(r.ms)), 14.0, soft);

    let names: Vec<String> = r.artists.iter().map(|a| a.name.to_uppercase()).collect();
    let mut y = 214.0;
    let rows: [(usize, f32); 4] = [(1, 50.0), (2, 28.0), (3, 20.0), (4, 15.0)];
    let mut left = names.as_slice();
    for (i, (n, size)) in rows.into_iter().enumerate() {
        if left.is_empty() {
            break;
        }
        let (now, rest) = left.split_at(n.min(left.len()));
        left = rest;
        y += center(y, &now.join("  •  "), size, if i == 0 { theme::accent_text() } else { fg }) + 8.0;
    }
    if let Some(hit) = r.tracks.first() {
        center(y.max(440.0) + 14.0, tr(p, "O hino da plateia", "The crowd's anthem"), 13.0, soft);
        center(y.max(440.0) + 32.0, &format!("“{}”", hit.name), 21.0, fg);
    }
}

/// Enquanto exporta: mostra o cartão e, quando a foto chega, grava.
fn export(app: &mut App, ctx: &egui::Context, data: &Data, period: Period, p: bool) {
    let Some((style, mut shot)) = app.recap.export.take() else { return };
    let art: Vec<CoverRef> = data.recap.tracks.iter().take(5).map(|t| cover_of(app, t.track)).collect();
    let took = shot.frame(ctx, vec2(CARD_W, CARD_H), |ui, card| match style {
        Style::Card => paint_card(ui, &mut app.music.covers, card, data, &art, period, p),
        Style::Festival => paint_festival(ui, card, data, period, p),
    });
    match took {
        Took::Waiting => app.recap.export = Some((style, shot)),
        took => shot::finish(app, took, &file_name(period, style), p),
    }
}

fn file_name(period: Period, style: Style) -> String {
    let when = match period {
        Period::Year { year } => year.to_string(),
        Period::Month { year, month } => format!("{year}-{month:02}"),
    };
    let what = if style == Style::Festival { "festival" } else { "retrospectiva" };
    format!("volumen-{what}-{when}.png")
}

// ------------------------------------------------------------------ Início

/// Faixa do Início que leva à retrospectiva, quando já há o que mostrar.
pub fn home_banner(app: &mut App, ui: &mut Ui, p: bool) {
    if app.music.lib.first_play_at().is_none() {
        return;
    }
    // No começo do mês ainda não há nada: mostra o que passou.
    let now = Period::month_of(now_ms());
    let mut period = now;
    let mut data = data_of(app, period);
    if data.recap.plays == 0 {
        period = now.step(-1);
        data = Arc::new(load(app, period));
    }
    let recap = &data.recap;
    if recap.plays == 0 {
        return;
    }
    let month = match period {
        Period::Month { month, .. } => month_name(month, p),
        Period::Year { .. } => "",
    };
    let heading = if p {
        format!("{}  Sua retrospectiva de {}", ic::CHART_BAR, month.to_lowercase())
    } else {
        format!("{}  Your {month} recap", ic::CHART_BAR)
    };
    let [(plays, plays_word), (songs, songs_word), _] = counts(recap, p);
    let summary = format!("{} · {plays} {plays_word} · {songs} {songs_word}", listened(recap.ms));
    ui.add_space(14.0);
    let card = theme::click_card(ui, &heading, |ui| {
        let w = ui.available_width();
        ui.set_min_width(w);
        ui.set_max_width(w);
        ui.horizontal(|ui| {
            // O texto quebra antes da seta em vez de passar por baixo dela.
            // Num texto só, os dois pedaços dividem a mesma linha de base.
            let mut line = egui::text::LayoutJob::default();
            let part = |font, color| egui::TextFormat { font_id: font, color, valign: Align::Center, ..Default::default() };
            line.append(&heading, 0.0, part(theme::bold_id(15.0), theme::text()));
            line.append(&summary, 10.0, part(FontId::proportional(13.0), theme::text_muted()));
            line.wrap.max_width = w - 32.0;
            let line = ui.painter().layout_job(line);
            ui.add(egui::Label::new(line).selectable(false));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(ic::CARET_RIGHT).size(18.0).color(theme::text_muted()));
            });
        });
    });
    if card.clicked() {
        app.go(Tab::Recap);
        app.recap.period = (period != now).then_some(period);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::shot::write_png;
    use egui::ColorImage;

    #[test]
    fn durations_and_file_names() {
        assert_eq!(listened(0), "0 min");
        assert_eq!(listened(500), "< 1 min");
        assert_eq!(listened(59 * 60_000), "59 min");
        assert_eq!(listened(725 * 60_000), "12 h 05 min");
        assert_eq!(file_name(Period::Year { year: 2027 }, Style::Card), "volumen-retrospectiva-2027.png");
        assert_eq!(file_name(Period::Month { year: 2027, month: 3 }, Style::Card), "volumen-retrospectiva-2027-03.png");
    }

    #[test]
    fn the_busiest_slot_needs_something_to_compare_with() {
        assert_eq!(busiest(&[0, 9, 0]), None);
        assert_eq!(busiest(&[3, 0, 9]), Some((2, 9)));
    }

    #[test]
    fn the_crop_is_written_as_a_png_of_the_same_size() {
        let full = ColorImage::filled([200, 100], Color32::from_rgb(10, 20, 30));
        let cut = full.region(&Rect::from_min_size(pos2(10.0, 5.0), vec2(60.0, 40.0)), Some(1.5));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cartão.png");
        write_png(&cut, &path).unwrap();
        let read = image::open(&path).unwrap().to_rgba8();
        assert_eq!(read.dimensions(), (90, 60));
        assert_eq!(read.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }
}
