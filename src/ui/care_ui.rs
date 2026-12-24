//! Pendências da biblioteca: o que falta em cada música, e o que o app pode fazer
//! por elas. Nada vai para a internet sem a pessoa ler antes o que será enviado.

use egui::{Align, Layout, RichText, Ui};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::jobs::{Progress, Suggestion};
use crate::music::library::Track;
use crate::music::online::{Fail, Found};
use crate::ui::batch::{self, Fill};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::{back, dialog, filter_ids, search_box, track_list};
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    Cover,
    Lyrics,
    Artist,
    Info,
    Sound,
}

impl Gap {
    pub const ALL: [Gap; 5] = [Gap::Artist, Gap::Cover, Gap::Info, Gap::Lyrics, Gap::Sound];
}

/// O que se vai buscar, à espera do sim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Lyrics,
    Info,
    BySound,
}

#[derive(Default)]
pub struct CareUi {
    /// Página aberta, e a lista dentro dela.
    pub open: bool,
    pub list: Option<Gap>,
    pub ask: Option<(Ask, Vec<i64>)>,
    /// A conferência do que se achou está na tela.
    pub review: bool,
    /// Trocar também o que já está preenchido.
    replace: bool,
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

/// A chave do AcoustID: a que a pessoa colou, ou a da compilação.
pub fn acoustid_key(app: &App) -> Option<String> {
    let own = app.config.acoustid_key.trim();
    if own.is_empty() { option_env!("VOLUMEN_ACOUSTID_KEY").map(str::to_string) } else { Some(own.to_string()) }
}

pub fn lacking(app: &App, gap: Gap) -> Vec<i64> {
    let m = &app.music;
    let with_lyrics = m.with_lyrics();
    let lacks = |t: &Track| match gap {
        Gap::Cover => m.facts.get(&t.id).is_some_and(|f| f.seen && !f.has_cover),
        Gap::Lyrics => !with_lyrics.contains(&t.id),
        Gap::Artist => t.artist.trim().is_empty(),
        Gap::Info => t.album.is_empty() || t.genre.is_empty() || t.year == 0,
        Gap::Sound => !m.facts.get(&t.id).is_some_and(|f| f.measured || f.unreadable),
    };
    m.tracks.iter().filter(|t| !t.missing && lacks(t)).map(|t| t.id).collect()
}

pub fn open(app: &mut App) {
    app.go(crate::app::Tab::Songs);
    app.lib.care.open = true;
    app.lib.care.list = None;
}

fn texts(gap: Gap, p: bool) -> (&'static str, &'static str, &'static str) {
    match gap {
        Gap::Artist => (ic::MICROPHONE_STAGE, tr(p, "Sem artista", "No artist"), tr(p, "Dá para reconhecer pelo som.", "They can be recognized by sound.")),
        Gap::Cover => (ic::IMAGE, tr(p, "Sem capa", "No cover"), tr(p, "Abra uma música para escolher a imagem, ou marque várias e use “Editar todas”.", "Open a song to pick an image, or select several and use “Edit all”.")),
        Gap::Info => (ic::VINYL_RECORD, tr(p, "Sem álbum, ano ou gênero", "No album, year or genre"), tr(p, "Procura no MusicBrainz e mostra antes de gravar.", "Looks on MusicBrainz and shows you before saving.")),
        Gap::Lyrics => (ic::TEXT_ALIGN_LEFT, tr(p, "Sem letra", "No lyrics"), tr(p, "Procura no LRCLIB, de preferência com o tempo de cada verso.", "Looks on LRCLIB, preferably with the time of each line.")),
        Gap::Sound => (ic::WAVEFORM, tr(p, "Som não medido", "Sound not measured"), tr(p, "BPM, tom, energia e silêncios. Feito aqui mesmo, sem internet.", "BPM, key, energy and silences. Done right here, no internet.")),
    }
}

pub fn render_page(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    if let Some(gap) = app.lib.care.list {
        let name = texts(gap, p).1;
        if back(ui, tr(p, "Pendências", "To fix")) {
            app.lib.care.list = None;
            return;
        }
        let ids = lacking(app, gap);
        theme::page_header(ui, name, "");
        ui.label(RichText::new(widgets::summary(p, ids.len(), 0)).color(theme::text_muted()));
        ui.add_space(10.0);
        search_box(app, ui, 260.0);
        ui.add_space(8.0);
        let ids = filter_ids(app, ids);
        return track_list(app, ui, &ids, name, None);
    }
    if back(ui, tr(p, "Músicas", "Songs")) {
        app.lib.care.open = false;
        return;
    }
    theme::page_header(ui, tr(p, "Pendências da biblioteca", "Library to-dos"), "");
    ui.label(RichText::new(tr(p, "O que falta nas suas músicas.", "What your songs are missing.")).color(theme::text_muted()));
    ui.add_space(12.0);
    for gap in Gap::ALL {
        row(app, ui, gap, p);
        ui.add_space(8.0);
    }
    let lost = app.music.tracks.iter().filter(|t| t.missing).count();
    if lost > 0 {
        card(ui, ic::FIRST_AID_KIT, tr(p, "Arquivos perdidos", "Lost files"), lost, tr(p, "O arquivo saiu do lugar em que estava.", "The file is no longer where it was."), |ui| {
            if ui.add(theme::ghost_button(tr(p, "Consertar…", "Repair…"))).clicked() {
                crate::ui::repair_ui::open(app, ui.ctx());
            }
        });
    }
}

fn card(ui: &mut Ui, icon: &str, name: &str, n: usize, hint: &str, actions: impl FnOnce(&mut Ui)) {
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icon).size(20.0).color(if n > 0 { theme::accent_text() } else { theme::text_faint() }));
            ui.label(RichText::new(name).font(theme::bold_id(15.0)));
            ui.label(RichText::new(n.to_string()).font(theme::bold_id(15.0)).color(theme::text_muted()));
        });
        ui.add(egui::Label::new(RichText::new(hint).size(13.0).color(theme::text_muted())).wrap());
        ui.horizontal_wrapped(actions);
    });
}

fn row(app: &mut App, ui: &mut Ui, gap: Gap, p: bool) {
    let ids = lacking(app, gap);
    let (icon, name, hint) = texts(gap, p);
    card(ui, icon, name, ids.len(), hint, |ui| {
        let running = match gap {
            Gap::Lyrics => app.music.jobs.lyrics.clone(),
            Gap::Info => app.music.jobs.info.clone(),
            Gap::Sound => app.music.jobs.sound.clone(),
            _ => Default::default(),
        };
        if let Some(stopped) = progress(ui, &running, p) {
            if stopped && gap == Gap::Sound {
                set_analyze(app, false);
            }
            return;
        }
        if ids.is_empty() {
            ui.label(RichText::new(tr(p, "Tudo em dia", "All good")).color(theme::text_muted()));
            return;
        }
        if ui.add(theme::ghost_button(tr(p, "Ver", "View"))).clicked() {
            app.lib.care.list = Some(gap);
        }
        let (label, ask) = match gap {
            Gap::Cover => return,
            Gap::Artist => (tr(p, "Reconhecer pelo som…", "Recognize by sound…"), Ask::BySound),
            Gap::Info => (tr(p, "Completar…", "Fill in…"), Ask::Info),
            Gap::Lyrics => (tr(p, "Buscar letras…", "Find lyrics…"), Ask::Lyrics),
            Gap::Sound => {
                if ui.add_enabled(app.engine.is_some(), theme::accent_button(tr(p, "Medir agora", "Measure now"))).clicked() {
                    set_analyze(app, true);
                }
                return;
            }
        };
        if ui.add(theme::accent_button(label)).clicked() {
            app.lib.care.ask = Some((ask, ids.clone()));
        }
    });
}

/// Barra de um trabalho andando, com o botão de parar. Devolve se foi parado agora;
/// `None` = não há trabalho.
fn progress(ui: &mut Ui, job: &Progress, p: bool) -> Option<bool> {
    let (done, total) = job.now()?;
    let f = done as f32 / total.max(1) as f32;
    let w = (ui.available_width() - 110.0).clamp(80.0, 360.0);
    ui.add(egui::ProgressBar::new(f).desired_width(w).text(format!("{done}/{total}")));
    if ui.add(theme::ghost_button(tr(p, "Parar", "Stop"))).clicked() {
        job.stop();
        return Some(true);
    }
    Some(false)
}

pub fn set_analyze(app: &mut App, on: bool) {
    app.config.analyze = on;
    app.config.save();
    app.music.measure(on);
}

/// Busca já autorizada para uma música só vai direto; o resto pergunta antes.
pub fn ask(app: &mut App, ctx: &egui::Context, what: Ask, ids: Vec<i64>) {
    let allowed = match what {
        Ask::Lyrics => app.config.online_lyrics,
        Ask::Info | Ask::BySound => app.config.online_info,
    };
    if allowed && ids.len() == 1 && (what != Ask::BySound || acoustid_key(app).is_some()) {
        start(app, ctx, what, &ids);
    } else {
        app.lib.care.ask = Some((what, ids));
    }
}

pub fn start(app: &mut App, ctx: &egui::Context, what: Ask, ids: &[i64]) {
    let tracks: Vec<Track> = ids.iter().filter_map(|i| app.music.track(*i)).filter(|t| !t.missing).cloned().collect();
    let db = app.music.db_path().to_path_buf();
    match what {
        Ask::Lyrics => app.music.jobs.find_lyrics(&db, tracks, ctx),
        Ask::Info => {
            app.music.jobs.find_info(tracks, None, ctx);
            app.lib.care.review = true;
        }
        Ask::BySound => {
            let (Some(key), Some(e)) = (acoustid_key(app), app.engine.as_ref()) else { return };
            app.music.jobs.find_info(tracks, Some((e.ffmpeg_path().to_path_buf(), key)), ctx);
            app.lib.care.review = true;
        }
    }
}

/// Avisa quando uma busca termina.
pub fn tick(app: &mut App) {
    let p = pt(app);
    let jobs = [app.music.jobs.lyrics.clone(), app.music.jobs.info.clone()];
    for (i, job) in jobs.iter().enumerate() {
        if job.now().is_some() || !job.unread() {
            continue;
        }
        job.read();
        if let Some(f) = job.take_fail() {
            let text = match f {
                Fail::Offline => tr(p, "Sem resposta do serviço. Confira a internet e tente de novo.", "The service didn't answer. Check your connection and try again."),
                Fail::Busy => tr(p, "O serviço pediu uma pausa. Tente de novo mais tarde.", "The service asked for a break. Try again later."),
                Fail::BadKey => tr(p, "O AcoustID não aceitou a chave. Confira em Configurações, Música e celular.", "AcoustID didn't accept the key. Check it in Settings, Music and phone."),
            };
            app.toast(text, true);
        } else if i == 0 {
            app.music.forget_lyrics();
            let text = match (job.hits(), p) {
                (0, true) => "Nenhuma letra encontrada".to_string(),
                (0, false) => "No lyrics found".to_string(),
                (1, true) => "1 letra encontrada".to_string(),
                (1, false) => "1 song got lyrics".to_string(),
                (n, true) => format!("{n} letras encontradas"),
                (n, false) => format!("{n} songs got lyrics"),
            };
            app.toast(text, false);
        }
    }
}

// ------------------------------------------------------------------ diálogos

pub fn render_dialogs(app: &mut App, ctx: &egui::Context) {
    ask_dialog(app, ctx);
    review_dialog(app, ctx);
}

fn ask_dialog(app: &mut App, ctx: &egui::Context) {
    let Some((what, ids)) = app.lib.care.ask.take() else { return };
    let p = pt(app);
    let n = ids.len();
    let ready = what != Ask::BySound || (acoustid_key(app).is_some() && app.engine.is_some());
    let (out, close) = dialog(ctx, "buscar-na-internet", 460.0, |ui| {
        let (title, sends, gets) = match what {
            Ask::Lyrics => (
                tr(p, "Buscar letras na internet", "Find lyrics online"),
                tr(p, "Vai para o LRCLIB: nome da música, artista e duração.", "Sent to LRCLIB: song name, artist and duration."),
                tr(p, "A letra fica guardada no app. Seus arquivos não mudam.", "Lyrics are kept in the app. Your files don't change."),
            ),
            Ask::Info => (
                tr(p, "Completar os dados pela internet", "Fill in details online"),
                tr(p, "Vai para o MusicBrainz: nome da música e artista.", "Sent to MusicBrainz: song name and artist."),
                tr(p, "Você confere antes de gravar, e dá para desfazer.", "You check before saving, and can undo it."),
            ),
            Ask::BySound => (
                tr(p, "Reconhecer pelo som", "Recognize by sound"),
                tr(p, "Vai para o AcoustID: a duração e uma impressão digital do som, calculada aqui. O áudio não é enviado.", "Sent to AcoustID: the duration and a sound fingerprint computed here. The audio isn't sent."),
                tr(p, "Você confere antes de gravar, e dá para desfazer.", "You check before saving, and can undo it."),
            ),
        };
        ui.label(theme::title(title, 19.0));
        for s in [sends, gets] {
            ui.add(egui::Label::new(RichText::new(s).color(theme::text_muted())).wrap());
        }
        if !ready {
            let s = tr(p, "Falta a chave do AcoustID, que é gratuita. Cole a sua em Configurações, Música e celular.", "The AcoustID key is missing; it's free. Paste yours in Settings, Music and phone.");
            ui.add(egui::Label::new(RichText::new(s).color(theme::danger())).wrap());
        }
        // Um pedido por segundo no MusicBrainz, dois por música.
        let secs = n as u64 * if what == Ask::Lyrics { 2 } else { 3 };
        if n > 20 {
            let min = secs / 60 + 1;
            let s = if p { format!("{n} músicas, uns {min} min. Dá para continuar ouvindo.") } else { format!("{n} songs, about {min} min. You can keep listening.") };
            ui.label(s);
        }
        ui.add_space(6.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, theme::accent_button(tr(p, "Buscar", "Search"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match out.or(close.then_some(false)) {
        Some(true) => {
            match what {
                Ask::Lyrics => app.config.online_lyrics = true,
                Ask::Info | Ask::BySound => app.config.online_info = true,
            }
            app.config.save();
            start(app, ctx, what, &ids);
        }
        Some(false) => {}
        None => app.lib.care.ask = Some((what, ids)),
    }
}

/// O que muda na música com o que se achou. Reconhecida pelo som, o nome e o artista
/// também entram; senão, foi por eles que se procurou.
fn changes(t: &Track, f: &Found, replace: bool) -> Fill {
    let pick = |old: &str, new: &str| ((old.trim().is_empty() || replace) && !new.is_empty() && old != new).then(|| new.to_string());
    let nameless = t.artist.trim().is_empty();
    let album = pick(&t.album, &f.album);
    let year = if t.year > 0 { t.year.to_string() } else { String::new() };
    // O artista do álbum só faz sentido junto do álbum que veio com ele.
    let same_album = album.is_some() || t.album == f.album;
    Fill {
        title: (f.by_sound && (nameless || replace) && t.title != f.title && !f.title.is_empty()).then(|| f.title.clone()),
        artist: (f.by_sound || nameless).then(|| pick(&t.artist, &f.artist)).flatten(),
        album,
        album_artist: same_album.then(|| pick(&t.album_artist, &f.album_artist)).flatten(),
        genre: pick(&t.genre, &f.genre),
        year: pick(&year, &if f.year > 0 { f.year.to_string() } else { String::new() }),
    }
}

fn describe(x: &Fill, credits: usize, p: bool) -> String {
    let named = |label: &str, v: &Option<String>| v.as_ref().map(|v| format!("{label}: {v}"));
    let mut all: Vec<String> = [
        named(tr(p, "Título", "Title"), &x.title),
        named(tr(p, "Artista", "Artist"), &x.artist),
        named(tr(p, "Álbum", "Album"), &x.album),
        named(tr(p, "Ano", "Year"), &x.year),
        named(tr(p, "Gênero", "Genre"), &x.genre),
    ]
    .into_iter()
    .flatten()
    .collect();
    match credits {
        0 => {}
        1 => all.push(tr(p, "1 crédito", "1 credit").into()),
        n if p => all.push(format!("{n} créditos")),
        n => all.push(format!("{n} credits")),
    }
    if all.is_empty() { tr(p, "Nada a mudar", "Nothing to change").into() } else { all.join(" · ") }
}

fn review_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.lib.care.review {
        return;
    }
    let p = pt(app);
    let job = app.music.jobs.info.clone();
    let list = app.music.jobs.suggestions.clone();
    let mut list = list.lock().unwrap();
    let mut replace = app.lib.care.replace;
    let (out, close) = dialog(ctx, "conferir-dados", 620.0, |ui| {
        ui.label(theme::title(tr(p, "Conferir antes de gravar", "Check before saving"), 19.0));
        let running = job.now().is_some();
        if running {
            ui.horizontal_wrapped(|ui| progress(ui, &job, p));
        }
        if list.is_empty() {
            if !running {
                ui.label(RichText::new(tr(p, "Não achei nenhuma destas músicas.", "None of these songs were found.")).color(theme::text_muted()));
            }
        } else {
            theme::check(ui, &mut replace, tr(p, "Trocar também o que já está preenchido", "Also replace what's already filled in"));
            let height = (ctx.content_rect().height() - 300.0).clamp(90.0, 380.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                for s in list.iter_mut() {
                    suggestion(ui, s, replace, p);
                }
            });
        }
        ui.add_space(6.0);
        let on = list.iter().filter(|s| s.on).count();
        let mut out = None;
        ui.horizontal(|ui| {
            let label = if p { format!("Gravar em {on}") } else { format!("Save to {on}") };
            if ui.add_enabled(on > 0 && !running, theme::accent_button(&label)).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    app.lib.care.replace = replace;
    match out.or(close.then_some(false)) {
        Some(true) => {
            let chosen: Vec<Suggestion> = std::mem::take(&mut *list).into_iter().filter(|s| s.on).collect();
            drop(list);
            app.lib.care.review = false;
            for s in &chosen {
                if !s.found.credits.is_empty() {
                    app.music.lib.set_credits(s.track.id, &s.found.mbid, &s.found.credits);
                }
            }
            let fills = chosen.iter().map(|s| (s.track.id, changes(&s.track, &s.found, replace))).filter(|x| x.1 != Fill::default());
            let fills: Vec<_> = fills.collect();
            if fills.is_empty() {
                return app.toast(tr(p, "Créditos guardados", "Credits saved"), false);
            }
            batch::fill(app, fills);
        }
        Some(false) => {
            job.stop();
            app.lib.care.review = false;
        }
        None => {}
    }
}

fn suggestion(ui: &mut Ui, s: &mut Suggestion, replace: bool, p: bool) {
    ui.horizontal(|ui| {
        theme::check(ui, &mut s.on, "");
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if !s.found.sure {
                    let tip = tr(p, "A duração não bate ou a gravação é incerta. Confira.", "The length differs or the match is unsure. Please check.");
                    ui.label(RichText::new(ic::QUESTION).color(theme::accent_text())).on_hover_text(tip);
                }
                ui.add(egui::Label::new(RichText::new(widgets::track_line(&s.track)).font(theme::bold_id(14.0))).truncate());
            });
            let what = describe(&changes(&s.track, &s.found, replace), s.found.credits.len(), p);
            ui.add(egui::Label::new(RichText::new(what).size(13.0).color(theme::text_muted())).wrap());
        });
    });
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_gaps_are_filled_unless_asked() {
        let t = Track { title: "um".into(), artist: "A".into(), genre: "Rock".into(), ..Default::default() };
        let f = Found { title: "Um".into(), artist: "A & B".into(), album: "Disco".into(), album_artist: "A".into(), year: 1990, genre: "Pop".into(), ..Default::default() };
        let x = changes(&t, &f, false);
        assert_eq!((x.title, x.artist, x.genre), (None, None, None));
        assert_eq!((x.album.as_deref(), x.album_artist.as_deref(), x.year.as_deref()), (Some("Disco"), Some("A"), Some("1990")));
        assert_eq!(changes(&t, &f, true).genre.as_deref(), Some("Pop"));
        assert_eq!(changes(&t, &f, true).title, None, "foi pelo nome que se procurou");
        let other = Track { album: "Outro".into(), ..t.clone() };
        assert_eq!(changes(&other, &f, false).album_artist, None, "o álbum é outro");
        let by_ear = changes(&Track { title: "faixa 01".into(), ..Default::default() }, &Found { by_sound: true, ..f }, false);
        assert_eq!((by_ear.title.as_deref(), by_ear.artist.as_deref()), (Some("Um"), Some("A & B")));
    }
}
