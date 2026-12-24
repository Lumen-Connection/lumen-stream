//! Biblioteca de música: músicas, álbuns, artistas, curtidas e playlists.

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::music::library::Track;
use crate::music::smart::Smart;
use crate::music::{ScanState, import};
use crate::ui::i18n::Lang;
use crate::ui::{palettes, theme};
use crate::ui::widgets::{self, CoverRef, tr};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Songs,
    Albums,
    Artists,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Added,
    Title,
    Artist,
    Duration,
    Plays,
}

/// Estado das telas da biblioteca (o que não é dado, nem precisa ser salvo).
#[derive(Default)]
pub struct LibraryUi {
    pub search: String,
    pub sort: Sort,
    pub descending: bool,
    pub view: View,
    /// Álbum ou artista aberto.
    pub group: Option<String>,
    pub open_playlist: Option<i64>,
    pub open_smart: Option<Smart>,
    pub selected: HashSet<i64>,
    last_clicked: Option<i64>,
    pub new_playlist: Option<(String, Vec<i64>)>,
    pub rename: Option<(i64, String)>,
    pub delete: Option<i64>,
    pub import_open: bool,
    pub import_url: String,
    /// Playlist que recebe o que o link tiver de novo.
    pub import_target: Option<i64>,
    /// Playlist por regras aberta.
    pub open_rule: Option<i64>,
    pub rule_edit: Option<crate::music::rules::RulePlaylist>,
    pub artist: crate::ui::artist_page::ArtistUi,
    pub care: crate::ui::care_ui::CareUi,
    pub lyrics: crate::ui::lyrics_ui::LyricsUi,
    pub discover: crate::ui::discover_ui::DiscoverUi,
    pub sheet: Option<crate::ui::song_sheet::Sheet>,
    /// Pasta de playlists sendo criada (0) ou renomeada, e a playlist que vai para ela.
    pub folder_name: Option<(i64, String, Option<i64>)>,
    m3u: std::sync::Arc<std::sync::Mutex<Option<Result<(i64, usize, usize), String>>>>,
    drag: Option<(usize, usize)>,
}

/// Ação escolhida num menu ou linha; aplicada depois de desenhar a lista.
enum Act {
    Play(i64),
    Like(i64),
    Queue(Vec<i64>, bool),
    AddTo(i64, Vec<i64>),
    NewWith(Vec<i64>),
    RemoveFrom(i64, Vec<i64>),
    Forget(Vec<i64>),
    EditTags(String),
    EditMany(Vec<i64>),
    Clean(Vec<i64>),
    Radio(i64),
    Path(i64),
    Sheet(i64),
    Ask(crate::ui::care_ui::Ask, Vec<i64>),
    Fix(Fix),
    Reveal(String),
    Artist(String),
    Album(i64),
}

use crate::ui::artist_page::Fix;

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

// ------------------------------------------------------------------- páginas

pub fn render_songs(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = pt(app);
    if app.lib.group.is_some() {
        return render_group(app, ctx, ui);
    }
    if app.lib.care.open {
        return crate::ui::care_ui::render_page(app, ui);
    }
    theme::page_header(ui, tr(p, "Músicas", "Songs"), "");
    let total: i64 = app.music.tracks.iter().map(|t| t.duration_ms).sum();
    ui.label(
        RichText::new(widgets::summary(p, app.music.tracks.len(), total)).color(theme::text_muted()),
    );
    ui.add_space(10.0);
    toolbar(app, ctx, ui);
    ui.add_space(10.0);

    if app.music.tracks.is_empty() {
        return render_empty_library(app, ctx, ui);
    }
    match app.lib.view {
        View::Songs => {
            let ids = visible_ids(app, app.music.tracks.iter().map(|t| t.id).collect());
            play_row(app, ui, &ids, tr(p, "Biblioteca", "Library"));
            track_list(app, ui, &ids, tr(p, "Biblioteca", "Library"), None);
        }
        View::Albums | View::Artists => render_grid(app, ui),
    }
}

pub fn render_liked(app: &mut App, _ctx: &egui::Context, ui: &mut Ui) {
    let p = pt(app);
    let name = tr(p, "Músicas curtidas", "Liked songs");
    let mut liked: Vec<(i64, i64)> =
        app.music.tracks.iter().filter(|t| t.liked).map(|t| (t.liked_at, t.id)).collect();
    liked.sort_unstable_by(|a, b| b.cmp(a));
    let ids: Vec<i64> = liked.into_iter().map(|(_, id)| id).collect();
    hero(app, ui, &CoverRef::liked(), tr(p, "Coleção", "Collection"), name, &ids, None);
    ui.add_space(14.0);
    if ids.is_empty() {
        return widgets::empty_state(
            ui,
            ic::HEART,
            tr(p, "Nada curtido ainda", "Nothing liked yet"),
            tr(p, "Toque no coração de uma música e ela aparece aqui.", "Tap the heart on a song and it shows up here."),
        );
    }
    search_box(app, ui, 260.0);
    ui.add_space(8.0);
    let ids = filter_ids(app, ids);
    track_list(app, ui, &ids, name, None);
}

pub fn render_playlists(app: &mut App, _ctx: &egui::Context, ui: &mut Ui) {
    if let Some(id) = app.lib.open_playlist {
        if app.music.playlist(id).is_some() {
            return render_playlist(app, ui, id);
        }
        app.lib.open_playlist = None;
    }
    if let Some(id) = app.lib.open_rule {
        return crate::ui::rules_ui::render_page(app, ui, id);
    }
    if let Some(smart) = app.lib.open_smart {
        return render_smart(app, ui, smart);
    }
    let p = pt(app);
    theme::page_header(ui, "Playlists", "");
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        let new = format!("{}  {}", ic::PLUS, tr(p, "Nova playlist", "New playlist"));
        if ui.add(theme::accent_button(&new)).clicked() {
            app.lib.new_playlist = Some(Default::default());
        }
        let import = format!("{}  {}", ic::LINK, tr(p, "Importar do Spotify ou YouTube", "Import from Spotify or YouTube"));
        if ui.add(theme::ghost_button(&import)).clicked() {
            app.lib.import_target = None;
            app.lib.import_open = true;
        }
        let file = format!("{}  {}", ic::FILE_AUDIO, tr(p, "Abrir .m3u", "Open .m3u"));
        if ui.add(theme::ghost_button(&file)).clicked() {
            import_m3u(app, ui.ctx());
        }
        let folder = format!("{}  {}", ic::FOLDER_PLUS, tr(p, "Nova pasta", "New folder"));
        if ui.add(theme::ghost_button(&folder)).clicked() {
            app.lib.folder_name = Some((0, String::new(), None));
        }
    });
    ui.add_space(14.0);
    if !app.music.tracks.is_empty() {
        ui.label(theme::title(tr(p, "Automáticas", "Automatic"), 18.0));
        ui.add_space(4.0);
        smart_cards(app, ui);
        crate::ui::rules_ui::cards(app, ui);
        ui.add_space(6.0);
        crate::ui::discover_ui::mood_row(app, ui);
        ui.add_space(18.0);
        ui.label(theme::title(tr(p, "Suas playlists", "Your playlists"), 18.0));
        ui.add_space(4.0);
    }
    folders(app, ui);
    if app.music.playlists.is_empty() {
        return widgets::empty_state(
            ui,
            ic::PLAYLIST,
            tr(p, "Nenhuma playlist", "No playlists"),
            tr(p, "Crie uma ou cole o link de uma que você já tem.", "Create one or paste a link to one you already have."),
        );
    }
    let known = |f: i64| app.music.folders.iter().any(|x| x.id == f);
    let cards: Vec<_> = app.music.playlists.iter().filter(|x| !known(x.folder)).map(|x| x.id).collect();
    playlist_cards(app, ui, &cards, usize::MAX);
}

/// Cada pasta com as playlists dela; clicar no nome fecha ou abre.
fn folders(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    for f in app.music.folders.clone() {
        let cards: Vec<_> = app.music.playlists.iter().filter(|x| x.folder == f.id).map(|x| x.id).collect();
        ui.horizontal(|ui| {
            // A altura do botão "…" desde o começo: sem ela o nome fica mais alto que ele.
            ui.set_min_height(34.0);
            let caret = if f.closed { ic::CARET_RIGHT } else { ic::CARET_DOWN };
            let label = format!("{caret}  {}  {}", ic::FOLDER, f.name);
            let text = RichText::new(label).font(theme::bold_id(15.0)).color(theme::text());
            let w = (ui.available_width() - 90.0).max(80.0);
            let name = ui.scope(|ui| {
                ui.set_max_width(w);
                ui.add(egui::Button::new(text).frame(false).truncate())
            });
            if name.inner.clicked() {
                app.music.lib.close_folder(f.id, !f.closed);
            }
            ui.label(RichText::new(cards.len().to_string()).color(theme::text_muted()));
            let more = theme::icon_button(ui, ic::DOTS_THREE, 18.0, false, tr(p, "Pasta", "Folder"));
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(190.0);
                if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Renomear", "Rename")) {
                    app.lib.folder_name = Some((f.id, f.name.clone(), None));
                }
                // As playlists voltam para fora: nada se perde, não precisa perguntar.
                if menu_item(ui, ic::FOLDER_MINUS, tr(p, "Desfazer a pasta", "Ungroup")) {
                    app.music.lib.delete_folder(f.id);
                }
            });
        });
        if !f.closed {
            if cards.is_empty() {
                let hint = tr(p, "Vazia. Clique com o botão direito numa playlist para movê-la para cá.", "Empty. Right-click a playlist to move it here.");
                ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
            }
            playlist_cards(app, ui, &cards, usize::MAX);
        }
        ui.add_space(8.0);
    }
}

fn folder_dialog(app: &mut App, ctx: &egui::Context) {
    let Some((id, mut name, playlist)) = app.lib.folder_name.take() else { return };
    let p = pt(app);
    let (title, ok) = match id {
        0 => (tr(p, "Nova pasta", "New folder"), tr(p, "Criar", "Create")),
        _ => (tr(p, "Renomear pasta", "Rename folder"), tr(p, "Salvar", "Save")),
    };
    match name_dialog(ctx, title, ok, &mut name, p) {
        Some(true) if name.trim().is_empty() => {}
        Some(true) if id > 0 => app.music.lib.rename_folder(id, name.trim()),
        Some(true) => {
            let new = app.music.lib.create_folder(name.trim());
            if let Some(pl) = playlist {
                app.music.lib.move_to_folder(pl, new);
            }
        }
        Some(false) => {}
        None => app.lib.folder_name = Some((id, name, playlist)),
    }
}

// ------------------------------------------------------ playlists inteligentes

pub fn smart_name(smart: Smart, p: bool) -> &'static str {
    match smart {
        Smart::Week => tr(p, "Sua semana", "Your week"),
        Smart::MostPlayed => tr(p, "Mais tocadas", "Most played"),
        Smart::Recent => tr(p, "Adicionadas há pouco", "Recently added"),
        Smart::Forgotten => tr(p, "Curtidas esquecidas", "Forgotten likes"),
        Smart::Unheard => tr(p, "Nunca ouvidas", "Never played"),
    }
}

fn smart_hint(smart: Smart, p: bool) -> &'static str {
    match smart {
        Smart::Week => tr(p, "Uma mistura do que você ouve, do que esqueceu e do que nunca tocou. Muda toda segunda.", "A mix of what you play, what you forgot and what you never heard. Changes every Monday."),
        Smart::MostPlayed => tr(p, "As que você mais ouviu aparecem aqui.", "The songs you play most show up here."),
        Smart::Recent => tr(p, "O que entrar na biblioteca aparece aqui.", "Whatever joins the library shows up here."),
        Smart::Forgotten => tr(
            p,
            "Curtidas que você não ouve há 30 dias aparecem aqui.",
            "Liked songs you haven't played in 30 days show up here.",
        ),
        Smart::Unheard => tr(p, "Você já ouviu tudo o que tem.", "You've played everything you have."),
    }
}

pub fn smart_cover(smart: Smart) -> CoverRef {
    let (icon, turn) = match smart {
        Smart::Week => (ic::CALENDAR_STAR, 0.72),
        Smart::MostPlayed => (ic::FIRE, 0.0),
        Smart::Recent => (ic::SPARKLE, 0.18),
        Smart::Forgotten => (ic::CLOCK_COUNTER_CLOCKWISE, 0.36),
        Smart::Unheard => (ic::HEADPHONES, 0.54),
    };
    // Um tom para cada uma, todos puxados do destaque do tema.
    let base = palettes::mix(theme::accent(), theme::text_muted(), turn);
    CoverRef { art: None, colors: (base, palettes::mix(base, Color32::BLACK, 0.45)), icon, round: false }
}

fn smart_ids(app: &App, smart: Smart) -> Vec<i64> {
    app.music.smart_ids(smart)
}

/// As automáticas; também na página inicial.
pub fn smart_cards(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let mut left: &[Smart] = &Smart::ALL;
    while !left.is_empty() {
        widgets::card_row(ui, 150.0, |ui, cols, w| {
            let (now, rest) = left.split_at(cols.min(left.len()));
            left = rest;
            for smart in now {
                let ids = smart_ids(app, *smart);
                let name = smart_name(*smart, p);
                let total = ids.iter().filter_map(|i| app.music.track(*i)).map(|t| t.duration_ms).sum();
                let sub = widgets::summary(p, ids.len(), total);
                let c = widgets::cover_card(ui, &mut app.music.covers, w, &smart_cover(*smart), name, &sub);
                if c.play && !ids.is_empty() {
                    app.music.play_all(ids.clone(), name);
                } else if c.open || c.play {
                    app.go(Tab::Playlists);
                    app.lib.open_smart = Some(*smart);
                }
                if let Some(r) = c.response {
                    egui::Popup::context_menu(&r).show(|ui| {
                        ui.set_min_width(190.0);
                        if menu_item(ui, ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) {
                            app.music.enqueue(&ids, false);
                        }
                    });
                }
            }
        });
    }
}

fn render_smart(app: &mut App, ui: &mut Ui, smart: Smart) {
    let p = pt(app);
    if back(ui, "Playlists") {
        app.lib.open_smart = None;
        return;
    }
    let name = smart_name(smart, p);
    let ids = smart_ids(app, smart);
    let extra = (smart == Smart::Week).then(|| tr(p, "muda toda segunda", "changes every Monday").to_string());
    hero(app, ui, &smart_cover(smart), tr(p, "Automática", "Automatic"), name, &ids, extra);
    ui.add_space(14.0);
    if ids.is_empty() {
        return widgets::empty_state(ui, smart_cover(smart).icon, tr(p, "Nada por aqui", "Nothing here"), smart_hint(smart, p));
    }
    search_box(app, ui, 260.0);
    ui.add_space(8.0);
    let ids = filter_ids(app, ids);
    track_list(app, ui, &ids, name, None);
}

/// Grade de playlists; também usada na página inicial.
pub fn playlist_cards(app: &mut App, ui: &mut Ui, ids: &[i64], max_rows: usize) {
    let p = pt(app);
    let mut left = ids;
    for row in 0.. {
        if left.is_empty() || row == max_rows {
            break;
        }
        widgets::card_row(ui, 172.0, |ui, cols, w| {
            let (now, rest) = left.split_at(cols.min(left.len()));
            left = rest;
            for id in now {
                let Some(pl) = app.music.playlist(*id).cloned() else { continue };
                let tracks = app.music.playlist_ids(*id).to_vec();
                let first = tracks.first().and_then(|t| app.music.track(*t));
                let cover = CoverRef::playlist(&pl, first);
                let sub = widgets::summary(p, pl.count, pl.duration_ms);
                let c = widgets::cover_card(ui, &mut app.music.covers, w, &cover, &pl.name, &sub);
                if c.play {
                    app.music.play_all(tracks, &pl.name);
                } else if c.open {
                    open_playlist(app, *id);
                }
                if let Some(r) = c.response {
                    egui::Popup::context_menu(&r).show(|ui| playlist_menu(app, ui, *id, &pl.name));
                }
            }
        });
    }
}

pub fn open_playlist(app: &mut App, id: i64) {
    app.go(Tab::Playlists);
    app.lib.open_playlist = Some(id);
}

pub fn playlist_menu(app: &mut App, ui: &mut Ui, id: i64, name: &str) {
    let p = pt(app);
    ui.set_min_width(190.0);
    if menu_item(ui, ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) {
        let ids = app.music.playlist_ids(id).to_vec();
        app.music.enqueue(&ids, false);
    }
    let pinned = app.music.playlist(id).is_some_and(|x| x.pinned_at > 0);
    let (icon, label) = if pinned {
        (ic::PUSH_PIN_SLASH, tr(p, "Tirar da barra lateral", "Unpin from sidebar"))
    } else {
        (ic::PUSH_PIN, tr(p, "Fixar na barra lateral", "Pin to sidebar"))
    };
    if menu_item(ui, icon, label) {
        app.music.lib.pin_playlist(id, !pinned);
    }
    let label = format!("{}   {}", ic::FOLDER, tr(p, "Mover para a pasta", "Move to folder"));
    ui.menu_button(RichText::new(label).size(14.0), |ui| {
        ui.set_min_width(180.0);
        let now = app.music.playlist(id).map_or(0, |x| x.folder);
        let list = app.music.folders.clone();
        for f in list.iter().filter(|f| f.id != now) {
            if menu_item(ui, ic::FOLDER, &f.name) {
                app.music.lib.move_to_folder(id, f.id);
            }
        }
        if list.iter().any(|f| f.id == now) && menu_item(ui, ic::FOLDER_MINUS, tr(p, "Tirar da pasta", "Take out of folder")) {
            app.music.lib.move_to_folder(id, 0);
        }
        if menu_item(ui, ic::FOLDER_PLUS, tr(p, "Nova pasta…", "New folder…")) {
            app.lib.folder_name = Some((0, String::new(), Some(id)));
        }
    });
    if app.music.playlist_ids(id).len() > 2 && menu_item(ui, ic::METRONOME, tr(p, "Ordenar por ritmo e tom", "Sort by tempo and key")) {
        sort_by_sound(app, id);
    }
    let link = app.music.links.get(&id).cloned();
    let label = if link.is_some() {
        tr(p, "Buscar novidades do link", "Check the link for new songs")
    } else {
        tr(p, "Acompanhar um link…", "Follow a link…")
    };
    if menu_item(ui, ic::LINK, label) {
        follow(app, ui.ctx(), id);
    }
    if menu_item(ui, ic::EXPORT, tr(p, "Exportar .m3u8…", "Export .m3u8…")) {
        let ids = app.music.playlist_ids(id).to_vec();
        export_m3u(app, name, &ids);
    }
    if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Renomear", "Rename")) {
        app.lib.rename = Some((id, name.to_string()));
    }
    if menu_item(ui, ic::IMAGE, tr(p, "Escolher capa…", "Choose cover…")) {
        let picked = rfd::FileDialog::new().add_filter("Imagem", &["jpg", "jpeg", "png", "webp"]).pick_file();
        if let Some(f) = picked {
            // O mesmo arquivo pode ter sido editado desde a última vez.
            let path = f.to_string_lossy().to_string();
            app.music.covers.forget(&crate::music::covers::Art::Image(path.clone()));
            app.music.lib.set_playlist_cover(id, &path);
        }
    }
    if app.music.playlist(id).is_some_and(|x| !x.cover_image.is_empty())
        && menu_item(ui, ic::X, tr(p, "Remover capa", "Remove cover"))
    {
        app.music.lib.set_playlist_cover(id, "");
    }
    ui.separator();
    if menu_item(ui, ic::TRASH, tr(p, "Excluir playlist", "Delete playlist")) {
        app.lib.delete = Some(id);
    }
}

fn render_playlist(app: &mut App, ui: &mut Ui, id: i64) {
    let p = pt(app);
    let Some(pl) = app.music.playlist(id).cloned() else { return };
    if back(ui, "Playlists") {
        app.lib.open_playlist = None;
        return;
    }
    let ids = app.music.playlist_ids(id).to_vec();
    let cover = CoverRef::playlist(&pl, ids.first().and_then(|t| app.music.track(*t)));
    let more = hero(app, ui, &cover, "Playlist", &pl.name, &ids, None);
    if let Some(r) = more {
        egui::Popup::menu(&r).show(|ui| playlist_menu(app, ui, id, &pl.name));
    }
    ui.add_space(14.0);
    if ids.is_empty() {
        return widgets::empty_state(
            ui,
            ic::MUSIC_NOTES_PLUS,
            tr(p, "Playlist vazia", "Empty playlist"),
            tr(
                p,
                "Clique com o botão direito numa música e escolha “Adicionar à playlist”, ou arraste arquivos para cá.",
                "Right-click a song and choose “Add to playlist”, or drop files here.",
            ),
        );
    }
    ui.horizontal_wrapped(|ui| {
        search_box(app, ui, 260.0);
        if app.music.links.contains_key(&id) {
            let label = format!("{}  {}", ic::ARROWS_CLOCKWISE, tr(p, "Buscar novidades", "Check for new songs"));
            if ui.add(theme::ghost_button(&label)).clicked() {
                follow(app, ui.ctx(), id);
            }
        }
    });
    ui.add_space(8.0);
    let ids = filter_ids(app, ids);
    track_list(app, ui, &ids, &pl.name, Some(id));
}

fn sort_by_sound(app: &mut App, id: i64) {
    let p = pt(app);
    let old = app.music.playlist_ids(id).to_vec();
    let blind = old.iter().filter(|i| app.music.track(**i).is_some_and(|t| crate::music::mix::bpm_of(t, app.music.facts.get(i)) <= 0.0)).count();
    if blind == old.len() {
        let text = tr(p, "O som destas músicas ainda não foi medido. Meça em Pendências da biblioteca.", "These songs' sound hasn't been measured yet. Do it in Library to-dos.");
        return app.toast(text, false);
    }
    let new = crate::music::mix::order(&old, |i| app.music.track(i).cloned(), &app.music.facts);
    app.music.lib.reorder_playlist(id, &new);
    let mut text = tr(p, "Playlist ordenada por ritmo e tom", "Playlist sorted by tempo and key").to_string();
    if blind > 0 {
        text += &if p { format!(" ({blind} sem medida ficaram no fim)") } else { format!(" ({blind} not measured went last)") };
    }
    app.toast_with(text, crate::app::Undo::Order(id, old));
}

/// Vê o que há de novo no link da playlist, ou pergunta qual é ele.
fn follow(app: &mut App, ctx: &egui::Context, id: i64) {
    import::cancel(&app.music.import);
    app.lib.import_target = Some(id);
    app.lib.import_open = true;
    app.lib.import_url = app.music.links.get(&id).cloned().unwrap_or_default();
    if !app.lib.import_url.is_empty() {
        fetch(app, ctx);
    }
}

/// Lê o link do diálogo. Numa playlist que já existe, só interessa o que falta.
fn fetch(app: &mut App, ctx: &egui::Context) {
    let p = pt(app);
    let url = app.lib.import_url.clone();
    let update = app.lib.import_target.map(|playlist| {
        let known = app.music.lib.playlist_source(playlist).filter(|(u, _)| *u == url.trim()).map(|x| x.1);
        let have = app.music.playlist_ids(playlist).iter().filter_map(|i| app.music.track(*i));
        import::Update {
            playlist,
            known: known.unwrap_or_default().into_iter().collect(),
            have: have.map(|t| import::song_key(&t.title, &t.artist)).collect(),
        }
    });
    match (import::parse_source(&url), app.engine.clone()) {
        (Some(src), Some(engine)) => import::start(&app.music.import, engine, src, &url, update, ctx.clone()),
        (None, _) => app.toast(
            tr(p, "Esse link não é de playlist do Spotify nem do YouTube.", "That's not a Spotify or YouTube playlist link."),
            true,
        ),
        (_, None) => app.toast(tr(p, "O motor de download ainda está iniciando.", "The download engine is still starting."), true),
    }
}

pub fn export_m3u(app: &mut App, name: &str, ids: &[i64]) {
    let p = pt(app);
    let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let dialog = rfd::FileDialog::new().add_filter("Playlist", &["m3u8"]).set_file_name(format!("{safe}.m3u8"));
    let Some(mut out) = dialog.save_file() else { return };
    if out.extension().is_none() {
        out.set_extension("m3u8");
    }
    let list = crate::music::m3u::write(ids.iter().filter_map(|i| app.music.track(*i)));
    match crate::paths::write_atomic(&out, list.as_bytes()) {
        Ok(()) => app.toast(tr(p, "Playlist exportada", "Playlist exported"), false),
        Err(e) => app.toast(if p { format!("Não consegui exportar: {e}") } else { format!("Couldn't export: {e}") }, true),
    }
}

fn import_m3u(app: &mut App, ctx: &egui::Context) {
    let Some(file) = rfd::FileDialog::new().add_filter("Playlist", &["m3u8", "m3u"]).pick_file() else { return };
    let (slot, db, ctx) = (app.lib.m3u.clone(), app.music.db_path().to_path_buf(), ctx.clone());
    std::thread::spawn(move || {
        let lib = crate::music::library::Library::open(&db).map_err(|e| e.to_string());
        let r = lib.and_then(|lib| crate::music::m3u::import(&lib, &file));
        *slot.lock().unwrap() = Some(r);
        ctx.request_repaint();
    });
}

fn m3u_done(app: &mut App) {
    let p = pt(app);
    let done = app.lib.m3u.lock().unwrap().take();
    match done {
        Some(Ok((id, n, lost))) => {
            open_playlist(app, id);
            let mut text = if p { format!("{n} músicas na playlist") } else { format!("{n} songs in the playlist") };
            if lost > 0 {
                text += &if p { format!("; {lost} não encontradas") } else { format!("; {lost} not found") };
            }
            app.toast(text, false);
        }
        Some(Err(e)) if e.is_empty() => {
            app.toast(tr(p, "Não achei as músicas dessa playlist neste computador.", "None of that playlist's songs are on this computer."), true);
        }
        Some(Err(e)) => app.toast(e, true),
        None => {}
    }
}

fn render_group(app: &mut App, _ctx: &egui::Context, ui: &mut Ui) {
    let p = pt(app);
    let group = app.lib.group.clone().unwrap_or_default();
    if app.lib.view != View::Albums {
        return crate::ui::artist_page::render(app, ui, &group);
    }
    if back(ui, tr(p, "Álbuns", "Albums")) {
        app.lib.group = None;
        return;
    }
    let Some(album) = app.music.albums.get(&group).cloned() else {
        app.lib.group = None;
        return;
    };
    let Some(cover) = app.music.track(album.tracks[0]).map(CoverRef::track) else { return };
    let more = hero(app, ui, &cover, &album_kind(&album, p), &album.name, &album.tracks, None);
    if let Some(r) = more {
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(210.0);
            if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Editar todas…", "Edit all…")) {
                crate::ui::batch::open_edit(app, album.tracks.clone());
            }
            let name = album.artist.clone();
            if !name.is_empty() && menu_item(ui, ic::MICROPHONE_STAGE, tr(p, "Ir para o artista", "Go to artist")) {
                open_group(app, View::Artists, name);
            }
        });
    }
    ui.add_space(14.0);
    track_list(app, ui, &album.tracks, &album.name, None);
}

/// "Álbum · JENNIE · 2025"
fn album_kind(a: &crate::music::albums::Album, p: bool) -> String {
    let mut s = tr(p, "Álbum", "Album").to_string();
    let who = if a.artist.is_empty() { tr(p, "Vários artistas", "Various artists") } else { &a.artist };
    s += &format!(" · {who}");
    if a.year > 0 {
        s += &format!(" · {}", a.year);
    }
    s
}

struct Card {
    group: String,
    heading: String,
    sub: String,
    cover: CoverRef,
    ids: Vec<i64>,
}

pub fn artist_cover(app: &App, a: &crate::music::artists::Artist) -> CoverRef {
    let first = a.tracks.first().or(a.featured.first()).and_then(|i| app.music.track(*i));
    CoverRef::artist(app.music.artist_images.get(&a.key), first)
}

fn album_card(app: &App, a: &crate::music::albums::Album, p: bool) -> Option<Card> {
    let who = if a.artist.is_empty() { tr(p, "Vários artistas", "Various artists") } else { &a.artist };
    Some(Card {
        group: a.key.clone(),
        heading: a.name.clone(),
        sub: who.to_string(),
        cover: CoverRef::track(app.music.track(*a.tracks.first()?)?),
        ids: a.tracks.clone(),
    })
}

/// Desenha um cartão da grade e faz o que foi clicado nele.
fn group_card(app: &mut App, ui: &mut Ui, w: f32, view: View, c: &Card) {
    let done = widgets::cover_card(ui, &mut app.music.covers, w, &c.cover, &c.heading, &c.sub);
    if done.play {
        app.music.play_all(c.ids.clone(), &c.heading);
    } else if done.open {
        open_group(app, view, c.group.clone());
    }
    if let (Some(r), View::Artists, false) = (done.response, view, c.group.is_empty()) {
        egui::Popup::context_menu(&r).show(|ui| crate::ui::artist_page::menu(app, ui, &c.group));
    }
}

pub fn album_cards(app: &mut App, ui: &mut Ui, keys: &[String]) {
    let p = pt(app);
    let mut left = keys;
    while !left.is_empty() {
        widgets::card_row(ui, 162.0, |ui, cols, w| {
            let (now, rest) = left.split_at(cols.min(left.len()));
            left = rest;
            for key in now {
                let card = app.music.albums.get(key).and_then(|a| album_card(app, a, p));
                if let Some(c) = card {
                    group_card(app, ui, w, View::Albums, &c);
                }
            }
        });
    }
}

fn render_grid(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let view = app.lib.view;
    let albums = view == View::Albums;
    let query = import::fold(&app.lib.search);
    let hit = |s: &str| query.is_empty() || import::fold(s).contains(&query);
    let picks: Vec<usize> = if albums {
        let list = app.music.albums.list.iter().enumerate();
        list.filter(|(_, a)| hit(&a.name) || hit(&a.artist)).map(|x| x.0).collect()
    } else {
        app.music.artists.list.iter().enumerate().filter(|(_, a)| hit(&a.name)).map(|x| x.0).collect()
    };
    // Sem artista: um cartão só, no fim.
    let nobody: Vec<i64> = if albums || !query.is_empty() {
        Vec::new()
    } else {
        app.music.tracks.iter().filter(|t| t.artist.is_empty()).map(|t| t.id).collect()
    };
    let total = picks.len() + usize::from(!nobody.is_empty());
    if total == 0 {
        return widgets::empty_state(
            ui,
            if albums { ic::VINYL_RECORD } else { ic::MICROPHONE_STAGE },
            tr(p, "Nada por aqui", "Nothing here"),
            tr(p, "As músicas precisam ter álbum ou artista nas tags.", "Songs need album or artist tags."),
        );
    }
    let gap = 10.0;
    let (cols, w) = widgets::grid_fit(ui.available_width() + 16.0, 172.0, gap);
    let row_h = widgets::card_height(w) + gap;
    let rows = total.div_ceil(cols);
    let top = ui.cursor().min;
    let visible = visible_rows(ui, top.y, row_h, rows);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * row_h), Sense::hover());
    let time = |app: &App, ids: &[i64]| ids.iter().filter_map(|i| app.music.track(*i)).map(|t| t.duration_ms).sum();
    for row in visible {
        let rect = Rect::from_min_size(
            pos2(area.min.x, area.min.y + row as f32 * row_h),
            vec2(area.width(), row_h),
        )
        .expand2(vec2(8.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("grid", row)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for at in (row * cols..total).take(cols) {
                    let card = match picks.get(at) {
                        Some(i) if albums => app.music.albums.list.get(*i).and_then(|a| album_card(app, a, p)),
                        Some(i) => app.music.artists.list.get(*i).map(|a| {
                            let ids = a.all();
                            Card {
                                group: a.name.clone(),
                                heading: a.name.clone(),
                                sub: widgets::summary(p, a.count(), time(app, &ids)),
                                cover: artist_cover(app, a),
                                ids,
                            }
                        }),
                        None => Some(Card {
                            group: String::new(),
                            heading: tr(p, "Desconhecido", "Unknown").into(),
                            sub: widgets::summary(p, nobody.len(), time(app, &nobody)),
                            cover: CoverRef::artist(None, None),
                            ids: nobody.clone(),
                        }),
                    };
                    if let Some(c) = card {
                        group_card(app, ui, w, view, &c);
                    }
                }
            });
        });
    }
}

fn render_empty_library(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = pt(app);
    widgets::empty_state(
        ui,
        ic::MUSIC_NOTES,
        tr(p, "Sua biblioteca está vazia", "Your library is empty"),
        tr(
            p,
            "Adicione uma pasta com músicas, arraste arquivos para cá ou baixe algo: o que você baixar entra aqui sozinho.",
            "Add a music folder, drop files here or download something: downloads show up here on their own.",
        ),
    );
    ui.vertical_centered(|ui| {
        if ui
            .add(theme::accent_button(&format!("{}  {}", ic::FOLDER_PLUS, tr(p, "Adicionar pasta", "Add folder"))))
            .clicked()
        {
            add_folder(app, ctx);
        }
        ui.add_space(4.0);
        let dl = format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr(p, "Baixar música", "Download music"));
        if ui.add(theme::ghost_button(&dl)).clicked() {
            app.active_tab = Tab::Music;
        }
    });
}

/// Escolhe uma pasta, guarda na configuração e varre.
pub fn add_folder(app: &mut App, ctx: &egui::Context) {
    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
        if !app.config.music_folders.contains(&dir) {
            app.config.music_folders.push(dir);
            app.config.save();
        }
        app.music.start_scan(app.config.music_folders.clone(), ctx);
    }
}

// ------------------------------------------------------------------- partes

pub fn back(ui: &mut Ui, label: &str) -> bool {
    let text = RichText::new(format!("{}  {label}", ic::ARROW_LEFT)).color(theme::text_muted());
    let clicked = ui.add(egui::Button::new(text).frame(false)).clicked();
    ui.add_space(4.0);
    clicked
}

fn toolbar(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = pt(app);
    ui.horizontal_wrapped(|ui| {
        for (v, label) in [
            (View::Songs, tr(p, "Músicas", "Songs")),
            (View::Albums, tr(p, "Álbuns", "Albums")),
            (View::Artists, tr(p, "Artistas", "Artists")),
        ] {
            if ui.add(theme::choice(label, app.lib.view == v)).clicked() {
                app.lib.view = v;
            }
        }
        ui.add_space(6.0);
        search_box(app, ui, 220.0);
        if app.lib.view == View::Songs {
            sort_menu(app, ui);
        }
        let scanning = match *app.music.scan.lock().unwrap() {
            ScanState::Running { done, total } => Some((done, total)),
            _ => None,
        };
        match scanning {
            Some((done, total)) => {
                ui.add(egui::Spinner::new().size(16.0).color(theme::accent_text()));
                ui.label(RichText::new(format!("{done}/{total}")).color(theme::text_muted()));
            }
            None => {
                let has = !app.config.music_folders.is_empty();
                if has
                    && theme::icon_button(ui, ic::ARROWS_CLOCKWISE, 18.0, false, tr(p, "Procurar músicas novas nas pastas", "Look for new songs in your folders")).clicked()
                {
                    app.music.start_scan(app.config.music_folders.clone(), ctx);
                }
                if theme::icon_button(ui, ic::FOLDER_PLUS, 18.0, false, tr(p, "Adicionar pasta", "Add folder")).clicked() {
                    add_folder(app, ctx);
                }
            }
        }
        let tools = theme::icon_button(ui, ic::WRENCH, 18.0, false, tr(p, "Arrumar a biblioteca", "Tidy up the library"));
        egui::Popup::menu(&tools).show(|ui| {
            ui.set_min_width(250.0);
            if menu_item(ui, ic::CHECK_SQUARE, tr(p, "Pendências da biblioteca", "Library to-dos")) {
                crate::ui::care_ui::open(app);
            }
            if menu_item(ui, ic::BROOM, tr(p, "Limpar títulos…", "Clean up titles…")) {
                crate::ui::batch::open_clean(app, None);
            }
            if menu_item(ui, ic::FIRST_AID_KIT, tr(p, "Arquivos perdidos e repetidas…", "Lost files and duplicates…")) {
                crate::ui::repair_ui::open(app, ctx);
            }
            if menu_item(ui, ic::MICROPHONE_STAGE, tr(p, "Correções de artistas…", "Artist fixes…")) {
                app.lib.artist.show_rules = true;
            }
            if let Some((batch, n)) = app.music.lib.last_undo() {
                let label = if p { format!("Desfazer a última edição em lote ({n})") } else { format!("Undo the last batch edit ({n})") };
                if menu_item(ui, ic::ARROW_COUNTER_CLOCKWISE, &label) {
                    crate::ui::batch::undo(app, batch);
                }
            }
        });
    });
}

pub fn search_box(app: &mut App, ui: &mut Ui, width: f32) {
    let p = pt(app);
    ui.add(
        egui::TextEdit::singleline(&mut app.lib.search)
            .hint_text(format!("{}  {}", ic::MAGNIFYING_GLASS, tr(p, "Filtrar", "Filter")))
            .desired_width(width)
            .margin(vec2(10.0, 7.0)),
    );
}

fn sort_menu(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let name = |s: Sort| match s {
        Sort::Added => tr(p, "Adicionadas", "Added"),
        Sort::Title => tr(p, "Título", "Title"),
        Sort::Artist => tr(p, "Artista", "Artist"),
        Sort::Duration => tr(p, "Duração", "Duration"),
        Sort::Plays => tr(p, "Mais ouvidas", "Most played"),
    };
    let arrow = if app.lib.descending { ic::SORT_DESCENDING } else { ic::SORT_ASCENDING };
    let b = ui.add(theme::ghost_button(&format!("{arrow}  {}", name(app.lib.sort))));
    egui::Popup::menu(&b).show(|ui| {
        ui.set_min_width(170.0);
        for s in [Sort::Added, Sort::Title, Sort::Artist, Sort::Duration, Sort::Plays] {
            let icon = if app.lib.sort == s { ic::CHECK } else { " " };
            if menu_item(ui, icon, name(s)) {
                // Escolher de novo a mesma coluna inverte o sentido.
                app.lib.descending = app.lib.sort == s && !app.lib.descending;
                app.lib.sort = s;
            }
        }
    });
}

/// Cabeçalho grande de coleção: capa, nome, resumo e botões. `extra` completa o
/// resumo. Devolve o botão "…".
pub fn hero(
    app: &mut App,
    ui: &mut Ui,
    cover: &CoverRef,
    kind: &str,
    name: &str,
    ids: &[i64],
    extra: Option<String>,
) -> Option<egui::Response> {
    let p = pt(app);
    let narrow = theme::is_narrow(ui);
    let side = if narrow { 110.0 } else { 188.0 };
    let total: i64 = ids.iter().filter_map(|i| app.music.track(*i)).map(|t| t.duration_ms).sum();
    let mut more = None;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        widgets::paint_cover(ui, &mut app.music.covers, rect, 16, cover);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(if narrow { 0.0 } else { 28.0 });
            ui.label(RichText::new(kind).font(theme::bold_id(12.5)).color(theme::text_muted()));
            let size = if narrow { 22.0 } else { 34.0 };
            ui.add(egui::Label::new(theme::title(name, size)).truncate()).on_hover_text(name);
            let mut line = widgets::summary(p, ids.len(), total);
            if let Some(x) = extra {
                line += &format!(" · {x}");
            }
            ui.add(egui::Label::new(RichText::new(line).color(theme::text_muted())).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!ids.is_empty(), |ui| {
                    if widgets::play_button(ui, 46.0, false, tr(p, "Tocar", "Play")).clicked() {
                        app.music.play_all(ids.to_vec(), name);
                    }
                    ui.add_space(4.0);
                    let tip = tr(p, "Tocar em ordem aleatória", "Shuffle play");
                    if theme::icon_button(ui, ic::SHUFFLE, 22.0, false, tip).clicked() {
                        app.music.shuffle_all(ids.to_vec(), name);
                    }
                    let tip = tr(p, "Adicionar à fila", "Add to queue");
                    if theme::icon_button(ui, ic::QUEUE, 22.0, false, tip).clicked() {
                        app.music.enqueue(ids, false);
                    }
                });
                more = Some(theme::icon_button(ui, ic::DOTS_THREE, 22.0, false, tr(p, "Mais", "More")));
            });
        });
    });
    more
}

fn play_row(app: &mut App, ui: &mut Ui, ids: &[i64], name: &str) {
    let p = pt(app);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!ids.is_empty(), |ui| {
            let play = format!("{}  {}", ic::PLAY, tr(p, "Tocar tudo", "Play all"));
            if ui.add(theme::accent_button(&play)).clicked() {
                app.music.play_all(ids.to_vec(), name);
            }
            let shuffle = format!("{}  {}", ic::SHUFFLE, tr(p, "Aleatório", "Shuffle"));
            if ui.add(theme::ghost_button(&shuffle)).clicked() {
                app.music.shuffle_all(ids.to_vec(), name);
            }
        });
    });
    ui.add_space(6.0);
}

fn visible_ids(app: &App, ids: Vec<i64>) -> Vec<i64> {
    let mut ids = filter_ids(app, ids);
    let get = |id: &i64| app.music.track(*id).expect("id vindo da própria biblioteca");
    match app.lib.sort {
        Sort::Added => {} // já vem da mais nova para a mais antiga
        Sort::Title => ids.sort_by_cached_key(|i| import::fold(&get(i).title)),
        Sort::Artist => ids.sort_by_cached_key(|i| {
            let t = get(i);
            // Sem artista vai para o fim, não para o começo.
            (t.artist.is_empty(), import::fold(&t.artist), import::fold(&t.album), import::fold(&t.title))
        }),
        Sort::Duration => ids.sort_by_key(|i| get(i).duration_ms),
        Sort::Plays => ids.sort_by_key(|i| -get(i).play_count),
    }
    if app.lib.descending {
        ids.reverse();
    }
    ids
}

pub fn filter_ids(app: &App, ids: Vec<i64>) -> Vec<i64> {
    let q = import::fold(&app.lib.search);
    ids.into_iter()
        .filter(|id| app.music.track(*id).is_some_and(|t| matches(t, &q)))
        .collect()
}

/// Todas as palavras da busca aparecem no título, artista ou álbum.
pub fn matches(t: &Track, folded_query: &str) -> bool {
    if folded_query.is_empty() {
        return true;
    }
    let hay = import::fold(&format!("{} {} {}", t.title, t.artist, t.album));
    folded_query.split(' ').all(|w| hay.contains(w))
}

/// Linhas que aparecem na área rolável, com uma de folga de cada lado.
fn visible_rows(ui: &Ui, top: f32, row_h: f32, rows: usize) -> std::ops::Range<usize> {
    let clip = ui.clip_rect();
    let first = ((clip.min.y - top) / row_h).floor() as i64 - 1;
    let last = ((clip.max.y - top) / row_h).ceil() as i64 + 1;
    let n = rows as i64;
    first.clamp(0, n) as usize..last.clamp(0, n) as usize
}

// ------------------------------------------------------------ lista de faixas

/// Lista de músicas. Só desenha o que está na tela: com dez mil faixas custa o
/// mesmo que com vinte. Numa playlist sem filtro, dá para arrastar e reordenar.
pub fn track_list(app: &mut App, ui: &mut Ui, ids: &[i64], name: &str, playlist: Option<i64>) {
    let act = selection_bar(app, ui, playlist);
    if let Some(a) = act {
        apply(app, a, ids, name);
    }
    track_rows(app, ui, ids, name, playlist);
}

/// Só as linhas: páginas com mais de uma lista põem a barra de seleção uma vez.
pub fn track_rows(app: &mut App, ui: &mut Ui, ids: &[i64], name: &str, playlist: Option<i64>) {
    let p = pt(app);
    if ids.is_empty() {
        return widgets::empty_state(
            ui,
            ic::MAGNIFYING_GLASS,
            tr(p, "Nada encontrado", "Nothing found"),
            tr(p, "Tente outro termo no filtro.", "Try another filter term."),
        );
    }
    let mut act = None;
    let row_h = if theme::is_compact() { 46.0 } else { 56.0 };
    let width = ui.available_width();
    let (wide, show_album) = (width > 420.0, width > 720.0);
    let can_drag = playlist.is_some() && app.lib.search.is_empty() && app.lib.selected.len() < 2;
    let top = ui.cursor().min.y;
    let range = visible_rows(ui, top, row_h, ids.len());
    let (area, _) = ui.allocate_exact_size(vec2(width, ids.len() as f32 * row_h), Sense::hover());
    let current = app.music.queue.current;
    let playing = app.music.is_playing();

    for i in range {
        let Some(t) = app.music.track(ids[i]).cloned() else { continue };
        let rect = Rect::from_min_size(pos2(area.min.x, area.min.y + i as f32 * row_h), vec2(width, row_h));
        let sense = if can_drag { Sense::click_and_drag() } else { Sense::click() };
        let row = ui.interact(rect, ui.scope_id().with(("faixa", t.id)), sense);
        let hot = row.hovered() || row.contains_pointer() || row.has_focus();
        let selected = app.lib.selected.contains(&t.id);
        let is_current = current == Some(t.id);

        let bg = if selected {
            Some(theme::accent_soft())
        } else {
            hot.then(theme::bg_card_hover)
        };
        if let Some(c) = bg {
            ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), CornerRadius::same(10), c);
        }
        let painter = ui.painter().clone();
        let cy = rect.center().y;
        let dim = t.missing;

        // Número, tocando agora ou botão de tocar.
        let num = pos2(rect.min.x + 20.0, cy);
        if is_current && !hot {
            widgets::equalizer(ui, num, theme::accent_text(), playing);
        } else {
            let (text, font) = if hot {
                let icon = if is_current && playing { ic::PAUSE } else { ic::PLAY };
                (icon.to_string(), FontId::new(16.0, theme::fill_family()))
            } else {
                ((i + 1).to_string(), FontId::proportional(13.0))
            };
            painter.text(num, Align2::CENTER_CENTER, text, font, theme::text_muted());
        }
        let play_at = Rect::from_center_size(num, Vec2::splat(36.0));
        if ui.interact(play_at, row.id.with("tocar"), Sense::click()).clicked() {
            act = Some(Act::Play(t.id));
        }

        let art = row_h - 14.0;
        let cover = Rect::from_min_size(pos2(rect.min.x + 42.0, cy - art / 2.0), Vec2::splat(art));
        widgets::paint_cover(ui, &mut app.music.covers, cover, 7, &CoverRef::track(&t));

        // Da direita para a esquerda: menu, duração, coração. O resto é do título.
        let mut x = rect.max.x - 20.0;
        let more_at = Rect::from_center_size(pos2(x, cy), Vec2::splat(32.0));
        let more = ui.interact(more_at, row.id.with("mais"), Sense::click());
        if hot || more.hovered() {
            painter.text(more_at.center(), Align2::CENTER_CENTER, ic::DOTS_THREE, FontId::proportional(20.0), theme::text_muted());
        }
        x -= 26.0;
        if wide {
            let g = painter.layout_no_wrap(widgets::clock(t.duration_ms.max(0) as u64), FontId::proportional(13.0), theme::text_muted());
            painter.galley(pos2(x - g.size().x, cy - g.size().y / 2.0), g, theme::text_muted());
            x -= 58.0;
        }
        let like_at = Rect::from_center_size(pos2(x, cy), Vec2::splat(30.0));
        let like = ui.interact(like_at, row.id.with("curtir"), Sense::click());
        if t.liked || hot {
            let family = if t.liked { theme::fill_family() } else { egui::FontFamily::Proportional };
            let color = if t.liked { theme::accent_text() } else { theme::text_muted() };
            painter.text(like_at.center(), Align2::CENTER_CENTER, ic::HEART, FontId::new(17.0, family), color);
        }
        if like.on_hover_text(tr(p, "Curtir", "Like")).clicked() {
            act = Some(Act::Like(t.id));
        }
        x -= 24.0;

        let left = cover.max.x + 12.0;
        let album_w = if show_album { (x - left) * 0.36 } else { 0.0 };
        let title_w = x - left - album_w - 8.0;
        let fg = if is_current { theme::accent_text() } else if dim { theme::text_faint() } else { theme::text() };
        let g = theme::elided(&painter, &t.title, theme::bold_id(14.5), fg, title_w);
        painter.galley(pos2(left, cy - 18.0), g, fg);
        let sub = if dim {
            tr(p, "Arquivo não encontrado", "File not found").to_string()
        } else {
            widgets::artist_label(&t, p).to_string()
        };
        let g = theme::elided(&painter, &sub, FontId::proportional(12.5), theme::text_muted(), title_w);
        painter.galley(pos2(left, cy + 2.0), g, theme::text_muted());
        if show_album && !t.album.is_empty() {
            let g = theme::elided(&painter, &t.album, FontId::proportional(13.0), theme::text_muted(), album_w - 12.0);
            painter.galley(pos2(x - album_w, cy - g.size().y / 2.0), g, theme::text_muted());
        }

        row.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{} — {}", t.title, sub))
        });
        if row.double_clicked() || (row.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            act = Some(Act::Play(t.id));
        } else if row.clicked() {
            click_select(app, ui, ids, t.id);
        }
        if can_drag {
            drag_row(app, ui, &row, i, ids.len(), area, row_h);
        }
        // Menu sobre uma seleção de várias vale para todas elas.
        let targets: Vec<i64> = if selected && app.lib.selected.len() > 1 {
            ids.iter().copied().filter(|x| app.lib.selected.contains(x)).collect()
        } else {
            vec![t.id]
        };
        let menu = |ui: &mut Ui| track_menu(app, ui, &t, targets.clone(), playlist);
        let a = egui::Popup::menu(&more).show(menu).and_then(|r| r.inner);
        let b = egui::Popup::context_menu(&row).show(menu).and_then(|r| r.inner);
        act = a.or(b).or(act);
    }

    if let (Some((from, to)), Some(pid)) = (app.lib.drag, playlist) {
        let y = area.min.y + to as f32 * row_h;
        ui.painter().hline(area.x_range(), y, Stroke::new(2.0_f32, theme::accent()));
        if ui.input(|i| i.pointer.any_released() || !i.pointer.any_down()) {
            app.lib.drag = None;
            let mut order = ids.to_vec();
            let moved = order.remove(from.min(order.len() - 1));
            order.insert(if to > from { to - 1 } else { to }.min(order.len()), moved);
            if order != ids {
                app.music.lib.reorder_playlist(pid, &order);
            }
        }
    }
    if let Some(a) = act {
        apply(app, a, ids, name);
    }
}

fn click_select(app: &mut App, ui: &Ui, ids: &[i64], id: i64) {
    let m = ui.input(|i| i.modifiers);
    let sel = &mut app.lib.selected;
    if m.command {
        if !sel.remove(&id) {
            sel.insert(id);
        }
    } else if m.shift {
        let at = |x: i64| ids.iter().position(|i| *i == x);
        if let (Some(a), Some(b)) = (app.lib.last_clicked.and_then(at), at(id)) {
            sel.extend(&ids[a.min(b)..=a.max(b)]);
        }
    } else {
        let only = sel.len() == 1 && sel.contains(&id);
        sel.clear();
        if !only {
            sel.insert(id);
        }
    }
    app.lib.last_clicked = Some(id);
}

fn drag_row(app: &mut App, ui: &Ui, row: &egui::Response, i: usize, n: usize, area: Rect, row_h: f32) {
    if row.drag_started_by(egui::PointerButton::Primary) {
        app.lib.drag = Some((i, i));
    }
    if let (Some((from, _)), Some(p)) = (app.lib.drag, ui.input(|i| i.pointer.hover_pos())) {
        if from == i {
            let to = ((p.y - area.min.y) / row_h).round().clamp(0.0, n as f32) as usize;
            app.lib.drag = Some((from, to));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
}

/// Com duas ou mais marcadas, as ações em lote aparecem acima da lista.
fn selection_bar(app: &mut App, ui: &mut Ui, playlist: Option<i64>) -> Option<Act> {
    let p = pt(app);
    if app.lib.selected.len() < 2 {
        return None;
    }
    let ids: Vec<i64> = app.lib.selected.iter().copied().collect();
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        let n = format!("{} {}", ids.len(), tr(p, "selecionadas", "selected"));
        ui.label(RichText::new(n).font(theme::bold_id(14.0)));
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::QUEUE, tr(p, "Fila", "Queue")))).clicked() {
            act = Some(Act::Queue(ids.clone(), false));
        }
        let add = ui.add(theme::ghost_button(&format!("{}  Playlist", ic::PLUS)));
        if let Some(Some(a)) = egui::Popup::menu(&add).show(|ui| add_to_menu(app, ui, &ids)).map(|r| r.inner) {
            act = Some(a);
        }
        if let Some(pid) = playlist {
            let label = format!("{}  {}", ic::MINUS, tr(p, "Tirar da playlist", "Remove from playlist"));
            if ui.add(theme::ghost_button(&label)).clicked() {
                act = Some(Act::RemoveFrom(pid, ids.clone()));
            }
        }
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::PENCIL_SIMPLE, tr(p, "Editar", "Edit")))).clicked() {
            act = Some(Act::EditMany(ids.clone()));
        }
        if ui.add(theme::ghost_button(tr(p, "Limpar seleção", "Clear selection"))).clicked() {
            app.lib.selected.clear();
        }
    });
    ui.add_space(6.0);
    act
}

pub fn menu_item(ui: &mut Ui, icon: &str, label: &str) -> bool {
    let b = egui::Button::new(RichText::new(format!("{icon}   {label}")).size(14.0))
        .frame_when_inactive(false)
        .min_size(vec2(0.0, 30.0));
    let clicked = ui.add(b).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn add_to_menu(app: &App, ui: &mut Ui, ids: &[i64]) -> Option<Act> {
    let p = pt(app);
    ui.set_min_width(200.0);
    let mut act = None;
    if menu_item(ui, ic::PLUS, tr(p, "Nova playlist…", "New playlist…")) {
        act = Some(Act::NewWith(ids.to_vec()));
    }
    if !app.music.playlists.is_empty() {
        ui.separator();
    }
    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
        for pl in &app.music.playlists {
            if menu_item(ui, ic::PLAYLIST, &pl.name) {
                act = Some(Act::AddTo(pl.id, ids.to_vec()));
            }
        }
    });
    act
}

fn track_menu(app: &App, ui: &mut Ui, t: &Track, ids: Vec<i64>, playlist: Option<i64>) -> Option<Act> {
    let p = pt(app);
    ui.set_min_width(220.0);
    let one = ids.len() == 1;
    let mut act = None;
    if menu_item(ui, ic::SKIP_FORWARD, tr(p, "Tocar a seguir", "Play next")) {
        act = Some(Act::Queue(ids.clone(), true));
    }
    if menu_item(ui, ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) {
        act = Some(Act::Queue(ids.clone(), false));
    }
    let label = format!("{}   {}", ic::PLUS, tr(p, "Adicionar à playlist", "Add to playlist"));
    ui.menu_button(RichText::new(label).size(14.0), |ui| {
        if let Some(a) = add_to_menu(app, ui, &ids) {
            act = Some(a);
        }
    });
    if one {
        let label = if t.liked { tr(p, "Descurtir", "Unlike") } else { tr(p, "Curtir", "Like") };
        if menu_item(ui, ic::HEART, label) {
            act = Some(Act::Like(t.id));
        }
        if menu_item(ui, ic::RADIO, tr(p, "Rádio desta música", "Song radio")) {
            act = Some(Act::Radio(t.id));
        }
        if menu_item(ui, ic::PATH, tr(p, "Caminho até outra música…", "Path to another song…")) {
            act = Some(Act::Path(t.id));
        }
        ui.separator();
        let names = app.music.artists.of(t.id);
        let go = tr(p, "Ir para o artista", "Go to artist");
        if let [only] = names {
            if menu_item(ui, ic::MICROPHONE_STAGE, go) {
                act = Some(Act::Artist(only.clone()));
            }
        } else if !names.is_empty() {
            ui.menu_button(RichText::new(format!("{}   {go}", ic::MICROPHONE_STAGE)).size(14.0), |ui| {
                for n in names {
                    if menu_item(ui, ic::USER, n) {
                        act = Some(Act::Artist(n.clone()));
                    }
                }
            });
        }
        if !t.album.is_empty() && menu_item(ui, ic::VINYL_RECORD, tr(p, "Ir para o álbum", "Go to album")) {
            act = Some(Act::Album(t.id));
        }
        if menu_item(ui, ic::IDENTIFICATION_CARD, tr(p, "Ficha da música…", "Song details…")) {
            act = Some(Act::Sheet(t.id));
        }
        if !t.missing {
            if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Editar música e capa…", "Edit song and cover…")) {
                act = Some(Act::EditTags(t.path.clone()));
            }
            if menu_item(ui, ic::FOLDER_OPEN, tr(p, "Abrir pasta do arquivo", "Show in folder")) {
                act = Some(Act::Reveal(t.path.clone()));
            }
        }
        if !t.artist.is_empty() {
            let label = format!("{}   {}", ic::USERS, tr(p, "Corrigir artistas", "Fix artists"));
            ui.menu_button(RichText::new(label).size(14.0), |ui| {
                if let Some(f) = crate::ui::artist_page::song_fixes(app, ui, t) {
                    act = Some(Act::Fix(f));
                }
            });
        }
    } else {
        ui.separator();
        if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Editar todas…", "Edit all…")) {
            act = Some(Act::EditMany(ids.clone()));
        }
        if menu_item(ui, ic::BROOM, tr(p, "Limpar títulos…", "Clean up titles…")) {
            act = Some(Act::Clean(ids.clone()));
        }
    }
    if !t.missing {
        use crate::ui::care_ui::Ask;
        let label = format!("{}   {}", ic::GLOBE, tr(p, "Buscar na internet", "Look up online"));
        ui.menu_button(RichText::new(label).size(14.0), |ui| {
            ui.set_min_width(210.0);
            for (what, icon, label) in [
                (Ask::Info, ic::VINYL_RECORD, tr(p, "Álbum, ano e créditos…", "Album, year and credits…")),
                (Ask::Lyrics, ic::TEXT_ALIGN_LEFT, tr(p, "Letra…", "Lyrics…")),
                (Ask::BySound, ic::WAVEFORM, tr(p, "Reconhecer pelo som…", "Recognize by sound…")),
            ] {
                if menu_item(ui, icon, label) {
                    act = Some(Act::Ask(what, ids.clone()));
                }
            }
        });
    }
    ui.separator();
    if let Some(pid) = playlist {
        if menu_item(ui, ic::MINUS_CIRCLE, tr(p, "Tirar da playlist", "Remove from playlist")) {
            act = Some(Act::RemoveFrom(pid, ids.clone()));
        }
    }
    if menu_item(ui, ic::TRASH, tr(p, "Tirar da biblioteca", "Remove from library")) {
        act = Some(Act::Forget(ids));
    }
    act
}

/// Menu do botão direito de uma música fora das listas (os cartões do Início).
pub fn track_context_menu(app: &mut App, r: &egui::Response, t: &Track) {
    let menu = |ui: &mut Ui| track_menu(app, ui, t, vec![t.id], None);
    if let Some(act) = egui::Popup::context_menu(r).show(menu).and_then(|r| r.inner) {
        apply(app, act, &[t.id], "");
    }
}

fn apply(app: &mut App, act: Act, ids: &[i64], name: &str) {
    let p = pt(app);
    match act {
        Act::Play(id) => app.music.play(id, ids.to_vec(), name),
        Act::Like(id) => app.music.toggle_like(id),
        Act::Queue(t, next) => {
            app.music.enqueue(&t, next);
            app.toast(tr(p, "Adicionado à fila", "Added to queue"), false);
        }
        Act::AddTo(pid, t) => {
            let n = app.music.lib.add_to_playlist(pid, &t);
            let name = app.music.playlist(pid).map(|x| x.name.clone()).unwrap_or_default();
            let msg = match (p, n) {
                (true, 0) => format!("Já estava em {name}"),
                (false, 0) => format!("Already in {name}"),
                (true, _) => format!("Adicionado a {name}"),
                (false, _) => format!("Added to {name}"),
            };
            app.toast(msg, false);
            app.lib.selected.clear();
        }
        Act::NewWith(t) => app.lib.new_playlist = Some((String::new(), t)),
        Act::RemoveFrom(pid, t) => {
            for id in t {
                app.music.lib.remove_from_playlist(pid, id);
            }
            app.lib.selected.clear();
        }
        Act::Forget(t) => {
            for id in t {
                app.music.lib.remove_track(id);
            }
            app.lib.selected.clear();
            app.toast(
                tr(p, "Tirado da biblioteca. O arquivo continua no disco.", "Removed from library. The file is still on disk."),
                false,
            );
        }
        Act::EditTags(path) => app.open_tag_editor(path),
        Act::Reveal(path) => reveal(&path),
        Act::EditMany(ids) => crate::ui::batch::open_edit(app, ids),
        Act::Clean(ids) => crate::ui::batch::open_clean(app, Some(ids)),
        Act::Radio(id) => start_radio(app, id),
        Act::Path(id) => crate::ui::discover_ui::open_path(app, id),
        Act::Sheet(id) => crate::ui::song_sheet::open(app, id),
        // Só a janela sabe do contexto; o diálogo o pega no próximo quadro.
        Act::Ask(what, ids) => app.lib.care.ask = Some((what, ids)),
        Act::Fix(f) => crate::ui::artist_page::fix(app, f),
        Act::Artist(a) => open_group(app, View::Artists, a),
        Act::Album(id) => {
            if let Some(key) = app.music.albums.of(id).map(|a| a.key.clone()) {
                open_group(app, View::Albums, key);
            }
        }
    }
}

/// Abre um álbum (pela chave) ou um artista (pelo nome).
pub fn open_group(app: &mut App, view: View, name: String) {
    app.go(Tab::Songs);
    app.lib.view = view;
    app.lib.group = Some(name);
}

/// A página do artista principal da música.
pub fn open_artist_of(app: &mut App, t: &Track) {
    if let Some(name) = app.music.artists.of(t.id).first().cloned() {
        open_group(app, View::Artists, name);
    }
}

fn start_radio(app: &mut App, id: i64) {
    let p = pt(app);
    let title = app.music.track(id).map(|t| t.title.clone()).unwrap_or_default();
    let name = if p { format!("Rádio de {title}") } else { format!("{title} radio") };
    match app.music.play_radio(id, &name) {
        0 => app.toast(
            tr(p, "Não achei músicas parecidas na biblioteca. Gênero e ano nas etiquetas ajudam.", "No similar songs in your library. Genre and year tags help."),
            false,
        ),
        n if p => app.toast(format!("Rádio: {n} músicas parecidas na fila"), false),
        n => app.toast(format!("Radio: {n} similar songs queued"), false),
    }
}

/// Abre a pasta com o arquivo já selecionado (no Windows).
fn reveal(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn().ok();
    }
    #[cfg(not(windows))]
    if let Some(dir) = std::path::Path::new(path).parent() {
        open::that(dir).ok();
    }
}

// ------------------------------------------------------------------ diálogos

pub fn render_dialogs(app: &mut App, ctx: &egui::Context) {
    name_dialogs(app, ctx);
    delete_dialog(app, ctx);
    import_dialog(app, ctx);
    m3u_done(app);
    crate::ui::artist_page::render_dialogs(app, ctx);
    crate::ui::rules_ui::render_editor(app, ctx);
    crate::ui::repair_ui::render(app, ctx);
    folder_dialog(app, ctx);
    crate::ui::song_sheet::render(app, ctx);
    crate::ui::discover_ui::render_dialogs(app, ctx);
    crate::ui::lyrics_ui::render_dialogs(app, ctx);
    crate::ui::care_ui::render_dialogs(app, ctx);
}

pub fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let m = theme::modal(ctx, egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 60.0));
        add(ui)
    });
    let close = m.should_close();
    (m.inner, close)
}

fn name_dialogs(app: &mut App, ctx: &egui::Context) {
    let p = pt(app);
    if let Some((mut name, ids)) = app.lib.new_playlist.take() {
        let title = tr(p, "Nova playlist", "New playlist");
        match name_dialog(ctx, title, tr(p, "Criar", "Create"), &mut name, p) {
            Some(true) => {
                if let Ok(id) = app.music.lib.create_playlist(&name) {
                    if ids.is_empty() {
                        open_playlist(app, id);
                    } else {
                        apply(app, Act::AddTo(id, ids), &[], "");
                    }
                }
            }
            Some(false) => {}
            None => app.lib.new_playlist = Some((name, ids)),
        }
    }
    if let Some((id, mut name)) = app.lib.rename.take() {
        let title = tr(p, "Renomear playlist", "Rename playlist");
        match name_dialog(ctx, title, tr(p, "Salvar", "Save"), &mut name, p) {
            Some(true) => app.music.lib.rename_playlist(id, &name),
            Some(false) => {}
            None => app.lib.rename = Some((id, name)),
        }
    }
}

/// `Some(true)` confirmou, `Some(false)` desistiu, `None` continua aberto.
fn name_dialog(ctx: &egui::Context, title: &str, ok: &str, name: &mut String, p: bool) -> Option<bool> {
    let (choice, close) = dialog(ctx, "nome-playlist", 360.0, |ui| {
        ui.label(theme::title(title, 19.0));
        ui.add_space(4.0);
        let field = ui.add(
            egui::TextEdit::singleline(name)
                .hint_text(tr(p, "Nome", "Name"))
                .desired_width(f32::INFINITY)
                .margin(vec2(12.0, 10.0)),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !enter && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        ui.add_space(6.0);
        let mut out = enter.then_some(true);
        ui.horizontal(|ui| {
            if ui.add(theme::accent_button(ok)).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    choice.or(close.then_some(false))
}

fn delete_dialog(app: &mut App, ctx: &egui::Context) {
    let p = pt(app);
    let Some(id) = app.lib.delete else { return };
    let Some(name) = app.music.playlist(id).map(|x| x.name.clone()) else {
        app.lib.delete = None;
        return;
    };
    let (choice, close) = dialog(ctx, "excluir-playlist", 380.0, |ui| {
        let q = if p { format!("Excluir “{name}”?") } else { format!("Delete “{name}”?") };
        ui.add(egui::Label::new(theme::title(q, 19.0)).wrap());
        ui.label(
            RichText::new(tr(
                p,
                "A playlist some e isso não pode ser desfeito. As músicas continuam na biblioteca.",
                "The playlist is gone for good. The songs stay in your library.",
            ))
            .color(theme::text_muted()),
        );
        ui.add_space(6.0);
        let mut out = None;
        ui.horizontal(|ui| {
            let del = RichText::new(tr(p, "Excluir", "Delete"))
                .font(theme::bold_id(14.5))
                .color(crate::ui::palettes::on_color(theme::danger()));
            if ui.add(egui::Button::new(del).fill(theme::danger())).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
        });
        out
    });
    match choice.or(close.then_some(false)) {
        Some(true) => {
            app.music.lib.delete_playlist(id);
            app.lib.delete = None;
        }
        Some(false) => app.lib.delete = None,
        None => {}
    }
}

fn import_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.lib.import_open {
        return;
    }
    let p = pt(app);
    let state = app.music.import.clone();
    let target = app.lib.import_target;
    let following = target.and_then(|id| app.music.playlist(id)).map(|x| x.name.clone());
    enum Choice {
        Fetch,
        Download,
        Close,
    }
    let (choice, close) = dialog(ctx, "importar-playlist", 600.0, |ui| {
        let mut s = state.lock().unwrap();
        let mut out = None;
        let title = match &following {
            Some(name) if p => format!("Novidades para “{name}”"),
            Some(name) => format!("New songs for “{name}”"),
            None => tr(p, "Importar playlist", "Import playlist").to_string(),
        };
        ui.add(egui::Label::new(theme::title(title, 19.0)).truncate());
        ui.label(
            RichText::new(tr(
                p,
                "Cole o link de uma playlist ou álbum público do Spotify, ou de uma playlist do YouTube.",
                "Paste a link to a public Spotify playlist or album, or to a YouTube playlist.",
            ))
            .color(theme::text_muted()),
        );
        let busy = matches!(s.phase, import::Phase::Reading | import::Phase::Matching { .. });
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 110.0).max(120.0);
            let field = ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut app.lib.import_url)
                    .hint_text("https://open.spotify.com/playlist/…")
                    .desired_width(w)
                    .margin(vec2(12.0, 9.0)),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let go = ui.add_enabled(!busy, theme::accent_button(tr(p, "Buscar", "Fetch"))).clicked();
            if go || enter {
                out = Some(Choice::Fetch);
            }
        });
        match s.phase {
            import::Phase::Idle => {}
            import::Phase::Reading => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(theme::accent_text()));
                    ui.label(tr(p, "Lendo a playlist…", "Reading the playlist…"));
                });
            }
            import::Phase::Failed => {
                let msg = if s.error.is_empty() {
                    tr(p, "Não encontrei músicas nesse link. A playlist é pública?", "No songs found at that link. Is the playlist public?")
                } else {
                    &s.error
                };
                ui.add(egui::Label::new(RichText::new(msg).color(theme::danger())).wrap());
            }
            import::Phase::UpToDate => {
                let msg = tr(p, "Nada de novo: a playlist já tem tudo o que há no link.", "Nothing new: the playlist already has everything in the link.");
                ui.label(RichText::new(msg).color(theme::accent_text()));
            }
            import::Phase::Matching { done, total } => {
                ui.label(tr(
                    p,
                    "Procurando cada música no YouTube. A seleção libera quando terminar.",
                    "Looking for each song on YouTube. You can pick songs once it finishes.",
                ));
                ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).text(format!("{done}/{total}")));
            }
            import::Phase::Ready => {
                let doubt = s.items.iter().filter(|i| !i.confident).count();
                if doubt > 0 {
                    let msg = if p {
                        format!("{doubt} para conferir: o resultado não bateu bem com a música. Ficaram desmarcadas.")
                    } else {
                        format!("{doubt} to check: the match wasn't convincing, so they're unchecked.")
                    };
                    ui.label(RichText::new(msg).color(theme::accent_text()));
                }
            }
        }
        if !s.items.is_empty() {
            let editable = s.editable();
            if following.is_none() {
                ui.horizontal(|ui| {
                    ui.label(tr(p, "Nome", "Name"));
                    ui.add_enabled(editable, egui::TextEdit::singleline(&mut s.name).desired_width(320.0));
                });
            }
            let height = (ctx.content_rect().height() - 400.0).clamp(100.0, 340.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show_rows(
                ui,
                40.0,
                s.items.len(),
                |ui, rows| {
                    for i in rows {
                        import_row(ui, &mut s.items[i], editable, p);
                    }
                },
            );
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let n = s.selected().len();
            let label = match (p, following.is_some()) {
                (true, false) => format!("Baixar {n} e criar playlist"),
                (false, false) => format!("Download {n} and create playlist"),
                (true, true) => format!("Baixar {n} para a playlist"),
                (false, true) => format!("Download {n} into the playlist"),
            };
            if ui.add_enabled(s.editable() && n > 0, theme::accent_button(&label)).clicked() {
                out = Some(Choice::Download);
            }
            if ui.add(theme::ghost_button(tr(p, "Fechar", "Close"))).clicked() {
                out = Some(Choice::Close);
            }
        });
        out
    });
    match choice.or(close.then_some(Choice::Close)) {
        Some(Choice::Fetch) => fetch(app, ctx),
        Some(Choice::Download) => {
            download_import(app);
            app.lib.import_open = false;
        }
        Some(Choice::Close) => {
            // Nada novo também é resposta: a playlist passa a acompanhar o link.
            let news = {
                let s = state.lock().unwrap();
                (s.phase == import::Phase::UpToDate).then(|| (s.source.clone(), s.known()))
            };
            if let (Some(id), Some((url, known))) = (target, news) {
                app.music.lib.set_playlist_source(id, &url, &known);
            }
            import::cancel(&state);
            app.lib.import_open = false;
        }
        None => {}
    }
}

fn import_row(ui: &mut Ui, item: &mut import::Item, editable: bool, p: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ok = editable && !item.url.is_empty();
    row.add_enabled(ok, egui::Checkbox::without_text(&mut item.checked));
    let name = if item.artist.is_empty() { item.title.clone() } else { format!("{} — {}", item.title, item.artist) };
    let found = if item.url.is_empty() && editable {
        tr(p, "não encontrada", "not found").to_string()
    } else {
        item.found_title.clone()
    };
    let x = row.cursor().min.x;
    let w = rect.max.x - x - 8.0;
    let fg = if item.confident || !editable { theme::text() } else { theme::accent_text() };
    let g = theme::elided(ui.painter(), &name, FontId::proportional(14.0), fg, w);
    ui.painter().galley(pos2(x, rect.min.y), g, fg);
    if !found.is_empty() && found != item.title {
        let g = theme::elided(ui.painter(), &found, FontId::proportional(12.0), theme::text_muted(), w);
        ui.painter().galley(pos2(x, rect.min.y + 18.0), g, theme::text_muted());
    }
}

/// Cria a playlist e põe os downloads na fila; cada música entra na playlist
/// quando o arquivo chega.
fn download_import(app: &mut App) {
    let p = pt(app);
    let (name, items, target, source, known) = {
        let s = app.music.import.lock().unwrap();
        (s.name.clone(), s.selected(), s.target, s.source.clone(), s.known())
    };
    let id = match target {
        Some(id) => id,
        None => match app.music.lib.create_playlist(&name) {
            Ok(id) => id,
            Err(_) => return,
        },
    };
    app.music.lib.set_playlist_source(id, &source, &known);
    let base = app.music.lib.last_position(id);
    let folder = app.config.default_download_dir.clone();
    for (i, item) in items.iter().enumerate() {
        app.music.lib.want(&item.url, id, base + (i as i64 + 1) * 1024, &item.title, &item.artist);
        crate::queue::push_job(
            &app.queue.jobs,
            &app.queue.next_id,
            item.url.clone(),
            item.title.clone(),
            crate::app::MediaType::Music,
            app.config.music_format.clone(),
            app.config.quality.clone(),
            folder.clone(),
        );
    }
    import::cancel(&app.music.import);
    app.lib.import_url.clear();
    open_playlist(app, id);
    app.toast(
        if p {
            format!("{} músicas na fila de download", items.len())
        } else {
            format!("{} songs queued for download", items.len())
        },
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_words_in_any_field_ignoring_accents() {
        let t = Track {
            title: "Construção".into(),
            artist: "Chico Buarque".into(),
            album: "1971".into(),
            ..Default::default()
        };
        let q = |s: &str| matches(&t, &import::fold(s));
        assert!(q("") && q("construcao") && q("CHICO constru") && q("1971 buarque"));
        assert!(!q("chico caetano"));
    }
}
