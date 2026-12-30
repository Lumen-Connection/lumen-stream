//! Perfil do artista e as correções da separação de nomes.
//!
//! As correções valem para as músicas de hoje e para as que chegarem. O texto do
//! arquivo nunca muda, e cada uma pode ser desfeita.

use egui::{RichText, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Undo};
use crate::music::artists::key;
use crate::music::library::Track;
use crate::ui::cover_page;
use crate::ui::i18n::Lang;
use crate::ui::library_tab::{self, dialog, menu_item};
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

const TOP: usize = 5;

pub enum Dialog {
    /// Texto do arquivo e os nomes, um por linha.
    Split { raw: String, names: String },
    Merge { name: String, query: String },
}

#[derive(Default)]
pub struct ArtistUi {
    pub dialog: Option<Dialog>,
    pub show_rules: bool,
    /// Tempo ouvido do artista aberto: (época da biblioteca, artista, ms).
    listened: Option<(u64, String, i64)>,
}

/// Correção escolhida num menu.
pub enum Fix {
    One(String),
    Split(String),
    Merge(String),
    Hide(String),
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

// --------------------------------------------------------------------- página

pub fn render(app: &mut App, ui: &mut Ui, name: &str) {
    let p = pt(app);
    if name.is_empty() {
        return render_unknown(app, ui, p);
    }
    let Some(artist) = app.music.artists.get(name).cloned() else {
        // Juntado com outro ou tirado da lista de artistas.
        app.lib.group = None;
        return;
    };
    let all = artist.all();
    let cover = library_tab::artist_cover(app, &artist);
    let heard = heard(app, &artist.key, &all);
    let extra = (heard >= 60_000).then(|| {
        let (h, m) = (heard / 3_600_000, heard / 60_000 % 60);
        let time = if h > 0 { format!("{h} h {m:02} min") } else { format!("{m} min") };
        if p { format!("você ouviu {time}") } else { format!("you listened to {time}") }
    });
    if cover_page::open(app, ui, Some(tr(p, "Artistas", "Artists")), &cover) {
        app.lib.group = None;
        return;
    }
    let more = cover_page::hero(app, ui, &cover, &artist.name, &all, extra);
    egui::Popup::menu(&more).show(|ui| menu(app, ui, &artist.name));
    ui.add_space(16.0);
    library_tab::search_box(app, ui, 260.0);
    let filtering = !app.lib.search.trim().is_empty();

    let count = |id: &i64| app.music.track(*id).map_or(0, |t| t.play_count);
    let mut top: Vec<i64> = all.iter().copied().filter(|id| count(id) > 0).collect();
    top.sort_by_key(|id| std::cmp::Reverse(count(id)));
    top.truncate(TOP);
    let mut albums: Vec<String> = Vec::new();
    for id in &artist.tracks {
        if let Some(a) = app.music.albums.of(*id) {
            if !albums.contains(&a.key) {
                albums.push(a.key.clone());
            }
        }
    }
    let by_title = |mut ids: Vec<i64>| {
        ids.sort_by_cached_key(|i| app.music.track(*i).map(|t| key(&t.title)));
        ids
    };
    let (songs, guest) = (by_title(artist.tracks.clone()), by_title(artist.featured.clone()));

    // Com poucas músicas, a lista das mais tocadas só repetiria a de baixo.
    if !filtering && all.len() > TOP && top.len() > 1 {
        section(ui, tr(p, "Mais tocadas", "Most played"));
        ui.push_id("top", |ui| library_tab::track_rows(app, ui, &top, &artist.name, None));
    }
    if !filtering && !albums.is_empty() {
        section(ui, tr(p, "Álbuns", "Albums"));
        library_tab::album_cards(app, ui, &albums);
    }
    let mut empty = true;
    for (label, ids) in [(tr(p, "Músicas", "Songs"), songs), (tr(p, "Participações", "Appears on"), guest)] {
        let ids = library_tab::filter_ids(app, ids);
        if !ids.is_empty() {
            section(ui, label);
            // Uma barra de seleção só, na primeira lista que aparecer.
            ui.push_id(label, |ui| {
                if empty {
                    library_tab::track_list(app, ui, &ids, &artist.name, None);
                } else {
                    library_tab::track_rows(app, ui, &ids, &artist.name, None);
                }
            });
            empty = false;
        }
    }
    if empty {
        widgets::empty_state(ui, ic::MAGNIFYING_GLASS, tr(p, "Nada encontrado", "Nothing found"), tr(p, "Tente outro termo no filtro.", "Try another filter term."));
    }
}

fn section(ui: &mut Ui, s: &str) {
    ui.add_space(16.0);
    ui.label(theme::title(s, 18.0));
    ui.add_space(4.0);
}

fn render_unknown(app: &mut App, ui: &mut Ui, p: bool) {
    let ids: Vec<i64> = app.music.tracks.iter().filter(|t| t.artist.is_empty()).map(|t| t.id).collect();
    if ids.is_empty() {
        app.lib.group = None;
        return;
    }
    let name = tr(p, "Desconhecido", "Unknown");
    let cover = widgets::CoverRef::artist(None, None);
    if cover_page::open(app, ui, Some(tr(p, "Artistas", "Artists")), &cover) {
        app.lib.group = None;
        return;
    }
    cover_page::hero(app, ui, &cover, name, &ids, None);
    ui.add_space(16.0);
    library_tab::track_list(app, ui, &ids, name, None);
}

fn heard(app: &mut App, artist: &str, ids: &[i64]) -> i64 {
    let epoch = crate::music::library::epoch();
    match &app.lib.artist.listened {
        Some((e, a, ms)) if *e == epoch && a == artist => *ms,
        _ => {
            let by_track = app.music.lib.listened_by_track();
            let ms = ids.iter().filter_map(|i| by_track.get(i)).sum();
            app.lib.artist.listened = Some((epoch, artist.to_string(), ms));
            ms
        }
    }
}

// ---------------------------------------------------------------------- menus

/// Textos de arquivo em que o artista aparece junto de outros.
fn shared_credits(app: &App, name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let ids = app.music.artists.get(name).map(|a| a.all()).unwrap_or_default();
    for t in ids.iter().filter_map(|i| app.music.track(*i)) {
        if key(&t.artist) != key(name) && app.music.artists.of(t.id).len() > 1 && !out.contains(&t.artist) {
            out.push(t.artist.clone());
        }
    }
    out.truncate(12);
    out
}

/// Menu do perfil, também no botão direito do cartão.
pub fn menu(app: &mut App, ui: &mut Ui, name: &str) {
    let p = pt(app);
    ui.set_min_width(230.0);
    if menu_item(ui, ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) {
        let ids = app.music.artists.get(name).map(|a| a.all()).unwrap_or_default();
        app.enqueue(&ids, false);
    }
    ui.separator();
    if menu_item(ui, ic::IMAGE, tr(p, "Escolher foto…", "Choose photo…")) {
        if let Some(f) = rfd::FileDialog::new().add_filter(tr(p, "Imagem", "Image"), &["jpg", "jpeg", "png", "webp"]).pick_file() {
            let path = f.to_string_lossy().into_owned();
            app.music.covers.forget(&crate::music::covers::Art::Image(path.clone()));
            app.music.lib.set_artist_image(name, &path);
        }
    }
    if app.music.artist_images.contains_key(&key(name)) && menu_item(ui, ic::X, tr(p, "Tirar foto", "Remove photo")) {
        app.music.lib.set_artist_image(name, "");
    }
    ui.separator();
    let mut act = None;
    let credits = shared_credits(app, name);
    if !credits.is_empty() {
        let label = format!("{}   {}", ic::USER, tr(p, "É um artista só", "It's a single artist"));
        ui.menu_button(RichText::new(label).size(14.0), |ui| {
            for c in credits {
                if menu_item(ui, ic::CHECK, &c) {
                    act = Some(Fix::One(c));
                }
            }
        });
    }
    if menu_item(ui, ic::USERS, tr(p, "Separar artistas…", "Split artists…")) {
        act = Some(Fix::Split(name.to_string()));
    }
    if menu_item(ui, ic::ARROWS_MERGE, tr(p, "Juntar com outro artista…", "Merge with another artist…")) {
        act = Some(Fix::Merge(name.to_string()));
    }
    if menu_item(ui, ic::PROHIBIT, tr(p, "Não é artista", "Not an artist")) {
        act = Some(Fix::Hide(name.to_string()));
    }
    if let Some(f) = act {
        fix(app, f);
    }
}

/// As mesmas correções, a partir de uma música.
pub fn song_fixes(app: &App, ui: &mut Ui, t: &Track) -> Option<Fix> {
    let p = pt(app);
    ui.set_min_width(230.0);
    let names = app.music.artists.of(t.id);
    let mut out = None;
    if names.len() > 1 && menu_item(ui, ic::USER, tr(p, "É um artista só", "It's a single artist")) {
        out = Some(Fix::One(t.artist.clone()));
    }
    if menu_item(ui, ic::USERS, tr(p, "Separar artistas…", "Split artists…")) {
        out = Some(Fix::Split(t.artist.clone()));
    }
    for n in names.iter().take(6) {
        let label = if p { format!("Juntar {n} com outro…") } else { format!("Merge {n} with another…") };
        if menu_item(ui, ic::ARROWS_MERGE, &label) {
            out = Some(Fix::Merge(n.clone()));
        }
    }
    for n in names.iter().take(6) {
        let label = if p { format!("{n} não é artista") } else { format!("{n} is not an artist") };
        if menu_item(ui, ic::PROHIBIT, &label) {
            out = Some(Fix::Hide(n.clone()));
        }
    }
    out
}

pub fn fix(app: &mut App, f: Fix) {
    let p = pt(app);
    match f {
        Fix::One(raw) => {
            let undo = remember(app, &raw, "whole");
            app.music.lib.set_artist_split(&raw, std::slice::from_ref(&raw));
            app.toast_with(if p { format!("“{raw}” é um artista só") } else { format!("“{raw}” is a single artist") }, undo);
        }
        Fix::Hide(name) => {
            let undo = remember(app, &name, "hidden");
            app.music.lib.hide_artist(&name);
            app.toast_with(if p { format!("“{name}” saiu dos artistas") } else { format!("“{name}” is no longer an artist") }, undo);
        }
        Fix::Split(raw) => {
            let alone = Default::default();
            let names = crate::music::artists::split(&raw, &app.music.artist_rules, &alone).join("\n");
            app.lib.artist.dialog = Some(Dialog::Split { raw, names });
        }
        Fix::Merge(name) => app.lib.artist.dialog = Some(Dialog::Merge { name, query: String::new() }),
    }
}

fn remember(app: &App, name: &str, kind: &'static str) -> Undo {
    Undo::Artist { name: name.to_string(), kind, before: app.music.lib.artist_rule(name, kind) }
}

// ------------------------------------------------------------------- diálogos

pub fn render_dialogs(app: &mut App, ctx: &egui::Context) {
    let p = pt(app);
    match app.lib.artist.dialog.take() {
        Some(Dialog::Split { raw, mut names }) => match split_dialog(ctx, &raw, &mut names, p) {
            Some(true) => {
                let list: Vec<String> = names.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
                let undo = remember(app, &raw, "whole");
                app.music.lib.set_artist_split(&raw, &list);
                app.toast_with(if p { format!("Artistas: {}", list.join(", ")) } else { format!("Artists: {}", list.join(", ")) }, undo);
            }
            Some(false) => {}
            None => app.lib.artist.dialog = Some(Dialog::Split { raw, names }),
        },
        Some(Dialog::Merge { name, mut query }) => match merge_dialog(app, ctx, &name, &mut query, p) {
            Some(Some(into)) => {
                let undo = remember(app, &name, "alias");
                app.music.lib.merge_artist(&name, &into);
                app.toast_with(if p { format!("{name} agora é {into}") } else { format!("{name} is now {into}") }, undo);
                library_tab::open_group(app, library_tab::View::Artists, into);
            }
            Some(None) => {}
            None => app.lib.artist.dialog = Some(Dialog::Merge { name, query }),
        },
        None => {}
    }
    if app.lib.artist.show_rules {
        rules_dialog(app, ctx, p);
    }
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).color(theme::text_muted())).wrap());
}

fn split_dialog(ctx: &egui::Context, raw: &str, names: &mut String, p: bool) -> Option<bool> {
    let (out, close) = dialog(ctx, "separar-artistas", 420.0, |ui| {
        ui.label(theme::title(tr(p, "Separar artistas", "Split artists"), 19.0));
        let text = if p {
            format!("No arquivo está “{raw}”. Escreva um artista por linha; o principal vem primeiro. O arquivo não muda.")
        } else {
            format!("The file says “{raw}”. Write one artist per line, the main one first. The file doesn't change.")
        };
        note(ui, &text);
        ui.add(egui::TextEdit::multiline(names).desired_rows(4).desired_width(f32::INFINITY).margin(vec2(12.0, 10.0)));
        ui.add_space(4.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(!names.trim().is_empty(), theme::accent_button(tr(p, "Salvar", "Save"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    out.or(close.then_some(false))
}

/// `Some(Some(x))` = juntar com x; `Some(None)` = desistiu.
fn merge_dialog(app: &App, ctx: &egui::Context, name: &str, query: &mut String, p: bool) -> Option<Option<String>> {
    let (out, close) = dialog(ctx, "juntar-artista", 420.0, |ui| {
        let title = if p { format!("Juntar {name} com…") } else { format!("Merge {name} with…") };
        ui.add(egui::Label::new(theme::title(title, 19.0)).truncate());
        note(ui, tr(p, "Os dois viram um perfil só, com o nome que você escolher aqui.", "Both become a single profile, under the name you pick here."));
        let hint = tr(p, "Buscar artista", "Search artist");
        ui.add(egui::TextEdit::singleline(query).hint_text(hint).desired_width(f32::INFINITY).margin(vec2(12.0, 9.0)));
        let q = key(query);
        let mut out = None;
        egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
            let list = app.music.artists.list.iter();
            for a in list.filter(|a| a.key != key(name) && (query.trim().is_empty() || a.key.contains(&q))).take(60) {
                if menu_item(ui, ic::USER, &a.name) {
                    out = Some(Some(a.name.clone()));
                }
            }
        });
        if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
            out = Some(None);
        }
        out
    });
    out.or(close.then_some(None))
}

fn rules_dialog(app: &mut App, ctx: &egui::Context, p: bool) {
    let r = &app.music.artist_rules;
    let mut lines: Vec<(String, String, &'static str)> = Vec::new();
    for (k, names) in &r.whole {
        let text = match &names[..] {
            [one] => format!("{one}: {}", tr(p, "um artista só", "a single artist")),
            many => format!("{k} → {}", many.join(", ")),
        };
        lines.push((text, k.clone(), "whole"));
    }
    lines.extend(r.alias.iter().map(|(k, to)| (format!("{k} → {to}"), k.clone(), "alias")));
    lines.extend(r.hidden.iter().map(|(k, n)| {
        let name = if n.is_empty() { k } else { n };
        (format!("{name}: {}", tr(p, "não é artista", "not an artist")), k.clone(), "hidden")
    }));
    lines.sort();
    let mut drop = None;
    let (done, close) = dialog(ctx, "correcoes-artistas", 460.0, |ui| {
        ui.label(theme::title(tr(p, "Correções de artistas", "Artist fixes"), 19.0));
        note(
            ui,
            tr(
                p,
                "O que você ajustou na separação dos nomes. Para fazer uma nova, clique com o botão direito numa música ou num artista.",
                "What you changed in how names are split. To add one, right-click a song or an artist.",
            ),
        );
        if lines.is_empty() {
            ui.label(RichText::new(tr(p, "Nenhuma correção por enquanto.", "No fixes yet.")).color(theme::text_faint()));
        }
        egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for (text, k, kind) in &lines {
                ui.horizontal(|ui| {
                    if theme::icon_button(ui, ic::X, 15.0, false, tr(p, "Desfazer", "Undo")).clicked() {
                        drop = Some((k.clone(), *kind));
                    }
                    ui.add(egui::Label::new(text).truncate());
                });
            }
        });
        ui.add_space(4.0);
        ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked()
    });
    if let Some((k, kind)) = drop {
        app.music.lib.drop_artist_rule(&k, kind);
    }
    if done || close {
        app.lib.artist.show_rules = false;
    }
}
