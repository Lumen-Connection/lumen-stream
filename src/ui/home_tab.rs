//! Início: o que estava tocando, baixar um link e as prateleiras da biblioteca.

use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, MediaType, Tab};
use crate::db::database::HistoryEntry;
use crate::music::library::Track;
use crate::ui::i18n::Lang;
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::{library_tab, palettes, theme};

pub fn render(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let s = crate::ui::i18n::s(app.config.lang);
    let pt = app.config.lang == Lang::Pt;
    hero(app, ctx, ui, pt);
    ui.add_space(20.0);
    quick_download(app, ui, pt);
    crate::ui::recap_tab::home_banner(app, ui, pt);
    crate::ui::discover_ui::this_time_banner(app, ui);

    shelves(app, ui, pt);

    ui.add_space(22.0);
    shortcuts(app, ui, &s, pt);

    ui.add_space(22.0);
    ui.label(theme::title(s.home_recents, 20.0));
    ui.add_space(4.0);
    let mut recents: Vec<HistoryEntry> = Vec::new();
    for mt in ["music", "video", "convert"] {
        recents.extend(app.history_for(mt, 10));
    }
    recents.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    recents.truncate(8);
    if recents.is_empty() {
        ui.label(RichText::new(s.home_empty).color(theme::text_muted()));
    } else {
        render_recents(app, ui, &recents);
    }
}

/// Cartão grande do topo. Com música, continua de onde parou; sem biblioteca,
/// ensina a começar.
///
/// Margens: `pad` igual nos quatro lados e entre o texto e a capa; o bloco de texto
/// fica centralizado na altura. Entre linhas, XS; do texto aos botões, MD; entre um
/// botão e outro, LG de vão visível (a folga interna do ícone entra na conta).
fn hero(app: &mut App, ctx: &egui::Context, ui: &mut Ui, pt: bool) {
    let w = ui.available_width();
    let h = if w < 560.0 { 190.0 } else { 270.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    const ROUND: u8 = 18;
    // Sem nada tocando, a música mais recente da biblioteca faz as vezes de capa.
    let playing = app.music.current().is_some();
    let track = app.music.current().or_else(|| app.music.tracks.first()).cloned();
    let accent = theme::accent();
    let base = (palettes::mix(theme::bg_card(), accent, 0.42), theme::bg_card());
    widgets::paint_gradient(ui, &mut app.music.covers, rect, ROUND, base);

    use theme::space;
    let pad = if w < 560.0 { space::LG } else { space::XL };
    let mut text_w = w - pad * 2.0;
    if let Some(t) = &track {
        // A capa encosta na direita e some no degradê em direção ao texto.
        let art = Rect::from_min_max(pos2(rect.max.x - h, rect.min.y), rect.max);
        let big = app.music.covers.big(&crate::music::art(t)).filter(|_| !t.missing);
        let tex = big.map(|b| b.art.id()).or_else(|| {
            app.music.covers.get(&crate::music::art(t)).map(|c| c.tex.id())
        });
        if let Some(tex) = tex {
            let round = CornerRadius { ne: ROUND, se: ROUND, ..CornerRadius::ZERO };
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().add(egui::epaint::RectShape::filled(art, round, Color32::WHITE).with_texture(tex, uv));
            fade(ui, Rect::from_min_size(art.min, vec2(h * 0.55, h)), base, rect);
            text_w = w - h - pad * 2.0;
        }
    }

    let inner = Rect::from_min_size(rect.min + vec2(pad, pad), vec2(text_w.max(140.0), h - pad * 2.0));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    let ui = &mut c;
    let size = if w < 560.0 { 24.0 } else { 38.0 };
    let (kind, heading, sub) = match &track {
        Some(t) if playing => {
            let k = if app.music.is_playing() { tr(pt, "Tocando agora", "Now playing") } else { tr(pt, "Continue ouvindo", "Keep listening") };
            (k, t.title.clone(), widgets::artist_label(t, pt).to_string())
        }
        Some(t) => (tr(pt, "Adicionada há pouco", "Recently added"), t.title.clone(), widgets::artist_label(t, pt).to_string()),
        None => (
            brand!(),
            tr(pt, "Baixe, converta e ouça", "Download, convert and listen").to_string(),
            tr(pt, "Cole um link abaixo ou traga suas músicas para a biblioteca.", "Paste a link below or bring your songs into the library.").to_string(),
        ),
    };
    const BUTTON_H: f32 = 42.0;
    const ICON: f32 = 20.0;
    ui.spacing_mut().item_spacing.y = space::XS;
    // Medido, não estimado: cada tema tem a sua fonte.
    let title_font = theme::title(&heading, size);
    let title_h = egui::WidgetText::from(title_font).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().y;
    let line = |ui: &Ui, font| ui.painter().layout_no_wrap("A".into(), font, Color32::WHITE).size().y;
    let lines = line(ui, theme::bold_id(13.0)) + title_h + line(ui, egui::FontId::proportional(15.5));
    let free = inner.height() - (lines + 2.0 * space::XS + space::MD + BUTTON_H);
    ui.add_space((free / 2.0).max(0.0));
    ui.label(RichText::new(kind).font(theme::bold_id(13.0)).color(theme::text()));
    ui.add(egui::Label::new(theme::title(&heading, size)).truncate()).on_hover_text(&heading);
    ui.add(egui::Label::new(RichText::new(sub).size(15.5).color(palettes::mix(theme::text(), theme::text_muted(), 0.5))).truncate());
    ui.add_space(space::MD - space::XS);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::LG - theme::ICON_PAD * 2.0;
        let Some(t) = track else {
            if ui.add(theme::accent_button(&format!("{}  {}", ic::FOLDER_PLUS, tr(pt, "Adicionar pasta de músicas", "Add music folder"))).min_size(vec2(0.0, BUTTON_H))).clicked() {
                library_tab::add_folder(app, ctx);
            }
            return;
        };
        let on = app.music.is_playing();
        let (icon, label) = match (on, playing) {
            (true, _) => (ic::PAUSE, tr(pt, "Pausar", "Pause")),
            (_, true) => (ic::PLAY, tr(pt, "Continuar", "Resume")),
            _ => (ic::PLAY, tr(pt, "Começar a ouvir", "Start listening")),
        };
        let b = theme::accent_button(&format!("{icon}  {label}")).min_size(vec2(130.0, BUTTON_H)).corner_radius(CornerRadius::same(21));
        if ui.add_enabled(app.music.can_play(), b).clicked() {
            if playing {
                app.music.toggle();
            } else {
                let all = app.music.tracks.iter().map(|t| t.id).collect();
                app.music.play(t.id, all, tr(pt, "Biblioteca", "Library"));
            }
        }
        // O botão cheio não tem folga interna; a dele entra aqui.
        ui.add_space(theme::ICON_PAD);
        if theme::icon_button(ui, ic::HEART, ICON, t.liked, tr(pt, "Curtir", "Like")).clicked() {
            app.music.toggle_like(t.id);
        }
        let edit = tr(pt, "Editar música e capa", "Edit song and cover");
        if !t.missing && theme::icon_button(ui, ic::PENCIL_SIMPLE, ICON, false, edit).clicked() {
            app.open_tag_editor(t.path.clone());
        }
        if playing && theme::icon_button(ui, ic::ARROWS_OUT_SIMPLE, ICON, false, tr(pt, "Abrir em tela cheia", "Open full screen")).clicked() {
            app.player_ui.fullscreen = true;
        }
    });
}

/// Encobre a borda esquerda da capa com a cor do degradê, até sumir.
fn fade(ui: &Ui, r: Rect, (a, b): (Color32, Color32), card: Rect) {
    let mut m = egui::Mesh::default();
    let at = |p: egui::Pos2| {
        let (u, v) = ((p.x - card.min.x) / card.width(), (p.y - card.min.y) / card.height());
        palettes::mix(a, b, (u + v) / 2.0)
    };
    const N: u32 = 8;
    for i in 0..=N {
        let k = i as f32 / N as f32;
        let x = r.min.x + r.width() * k;
        // Suaviza as duas pontas: um degradê linear deixaria uma linha visível.
        let alpha = 1.0 - k * k * (3.0 - 2.0 * k);
        for y in [r.min.y, r.max.y] {
            let p = pos2(x, y);
            m.colored_vertex(p, at(p).gamma_multiply(alpha));
        }
        if i > 0 {
            let n = i * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(m));
}

fn quick_download(app: &mut App, ui: &mut Ui, pt: bool) {
    let mut submit = None;
    theme::card_frame().show(ui, |ui| {
        // Trava no painel: `set_min_width` é só um piso, e sem um teto o card
        // cresce junto com o conteúdo e vaza pela borda na janela estreita.
        let w = ui.available_width();
        ui.set_min_width(w);
        ui.set_max_width(w);
        let narrow = theme::is_narrow(ui);
        let field = |ui: &mut Ui, app: &mut App, w: f32| {
            let hint = tr(pt, "Cole o link de um vídeo ou música", "Paste a video or song link");
            let r = ui.add_sized(
                vec2(w, 42.0),
                egui::TextEdit::singleline(&mut app.video_url)
                    .hint_text(format!("{}  {hint}", ic::LINK))
                    .margin(vec2(14.0, 11.0)),
            );
            r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
        };
        let buttons = |ui: &mut Ui| {
            let size = vec2(104.0, 42.0);
            let mut out = None;
            if ui.add(theme::accent_button(&format!("{}  {}", ic::FILM_STRIP, tr(pt, "Vídeo", "Video"))).min_size(size)).clicked() {
                out = Some(MediaType::Video);
            }
            if ui.add(theme::ghost_button(&format!("{}  {}", ic::MUSIC_NOTE, tr(pt, "Música", "Music"))).min_size(size)).clicked() {
                out = Some(MediaType::Music);
            }
            out
        };
        if narrow {
            if field(ui, app, w) {
                submit = Some(MediaType::Video);
            }
            submit = ui.horizontal(buttons).inner.or(submit);
        } else {
            ui.horizontal(|ui| {
                let fw = (ui.available_width() - 2.0 * 104.0 - 2.0 * ui.spacing().item_spacing.x).max(80.0);
                if field(ui, app, fw) {
                    submit = Some(MediaType::Video);
                }
                submit = buttons(ui).or(submit);
            });
        }
    });
    if let Some(kind) = submit {
        let url = app.video_url.clone();
        app.start_url_download(url, kind);
    }
}

fn shelves(app: &mut App, ui: &mut Ui, pt: bool) {
    const MAX: usize = 12;
    if !app.music.tracks.is_empty() {
        shelf_title(ui, tr(pt, "Automáticas", "Automatic"));
        library_tab::smart_cards(app, ui);
    }
    let mut recent: Vec<_> = app.music.tracks.iter().filter(|t| t.last_played_at > 0).map(|t| (t.last_played_at, t.id)).collect();
    recent.sort_unstable_by(|a, b| b.cmp(a));
    let recent: Vec<i64> = recent.into_iter().take(MAX).map(|x| x.1).collect();
    track_shelf(app, ui, tr(pt, "De volta ao som", "Jump back in"), &recent, pt);

    if !app.music.playlists.is_empty() {
        shelf_title(ui, tr(pt, "Suas playlists", "Your playlists"));
        let ids: Vec<i64> = app.music.playlists.iter().map(|p| p.id).collect();
        library_tab::playlist_cards(app, ui, &ids, 1);
    }

    added_shelf(app, ui, tr(pt, "Adicionadas há pouco", "Recently added"), pt);

    let mut most: Vec<_> = app.music.tracks.iter().filter(|t| t.play_count > 2).map(|t| (t.play_count, t.id)).collect();
    most.sort_unstable_by(|a, b| b.cmp(a));
    let most: Vec<i64> = most.into_iter().take(MAX).map(|x| x.1).collect();
    track_shelf(app, ui, tr(pt, "Mais ouvidas", "Most played"), &most, pt);
}

fn shelf_title(ui: &mut Ui, s: &str) {
    ui.add_space(22.0);
    ui.label(theme::title(s, 20.0));
    ui.add_space(2.0);
}

/// O que chegou por último, um cartão por álbum: adicionar um disco inteiro não
/// pode encher a fileira com a mesma capa.
fn added_shelf(app: &mut App, ui: &mut Ui, title: &str, pt: bool) {
    if app.music.tracks.is_empty() {
        return;
    }
    shelf_title(ui, title);
    widgets::card_row(ui, 162.0, |ui, cols, w| {
        let mut cards: Vec<(String, Vec<i64>)> = Vec::new();
        for t in &app.music.tracks {
            let full = cards.len() == cols;
            let album = app.music.albums.of(t.id).map(|a| a.key.clone()).unwrap_or_default();
            match cards.iter_mut().find(|c| !album.is_empty() && c.0 == album) {
                Some(c) => c.1.push(t.id),
                None if full => {}
                None => cards.push((album, vec![t.id])),
            }
        }
        for (album, ids) in cards {
            let Some(t) = app.music.track(ids[0]).cloned() else { continue };
            let single = ids.len() == 1;
            let name = if single { &t.title } else { &t.album };
            let c = widgets::cover_card(ui, &mut app.music.covers, w, &CoverRef::track(&t), name, widgets::artist_label(&t, pt));
            let edit = single && song_actions(app, ui, &c, &t, pt);
            if edit {
                app.open_tag_editor(t.path.clone());
            } else if c.play || (c.open && single) {
                app.music.play_all(ids, name);
            } else if c.open {
                library_tab::open_group(app, library_tab::View::Albums, album);
            }
        }
    });
}

/// Uma fileira de capas: quantas couberem, sem rolagem lateral.
fn track_shelf(app: &mut App, ui: &mut Ui, title: &str, ids: &[i64], pt: bool) {
    if ids.is_empty() {
        return;
    }
    shelf_title(ui, title);
    widgets::card_row(ui, 162.0, |ui, cols, w| {
        for id in ids.iter().take(cols) {
            let Some(t) = app.music.track(*id).cloned() else { continue };
            let c = widgets::cover_card(ui, &mut app.music.covers, w, &CoverRef::track(&t), &t.title, widgets::artist_label(&t, pt));
            if song_actions(app, ui, &c, &t, pt) {
                app.open_tag_editor(t.path.clone());
            } else if c.open || c.play {
                app.music.play(*id, ids.to_vec(), title);
            }
        }
    });
}

/// O que dá para fazer com uma música direto no cartão: o menu do botão direito
/// e, ao passar o mouse, o lápis no canto da capa. Devolve se o lápis foi clicado.
fn song_actions(app: &mut App, ui: &mut Ui, card: &widgets::CardClick, t: &Track, pt: bool) -> bool {
    let Some(r) = &card.response else { return false };
    library_tab::track_context_menu(app, r, t);
    if t.missing || !(r.contains_pointer() || r.has_focus()) {
        return false;
    }
    // A capa fica a 8 px das bordas do cartão.
    let at = Rect::from_center_size(pos2(r.rect.max.x - 28.0, r.rect.min.y + 28.0), vec2(32.0, 32.0));
    let tip = tr(pt, "Editar música e capa", "Edit song and cover");
    let b = ui.interact(at, r.id.with("editar"), Sense::click());
    let fill = Color32::from_black_alpha(if b.hovered() { 220 } else { 170 });
    ui.painter().circle_filled(at.center(), 16.0, fill);
    theme::paint_icon(ui.painter(), at.center(), ic::PENCIL_SIMPLE, egui::FontId::proportional(17.0), Color32::WHITE);
    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    b.on_hover_text(tip).clicked()
}

fn shortcuts(app: &mut App, ui: &mut Ui, s: &crate::ui::i18n::Strings, pt: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::title(tr(pt, "Atalhos", "Shortcuts"), 20.0));
        let label = if app.home_edit { tr(pt, "Concluir", "Done") } else { tr(pt, "Editar", "Edit") };
        let icon = if app.home_edit { ic::CHECK } else { ic::PENCIL_SIMPLE };
        if ui.add(theme::ghost_button(&format!("{icon}  {label}"))).clicked() {
            app.home_edit = !app.home_edit;
            if !app.home_edit {
                app.config.save();
            }
        }
        if ui.add(theme::ghost_button(s.btn_clear_temp)).clicked() {
            app.clear_temp_files_toast();
        }
    });
    ui.add_space(4.0);
    if app.home_edit {
        return edit_shortcuts(app, ui, s, pt);
    }
    let (cards, pinned) = (&app.config.home_cards, &app.config.home_pinned);
    let (first, rest): (Vec<String>, Vec<String>) = cards.iter().cloned().partition(|c| pinned.contains(c));
    let mut nav = None;
    ui.horizontal_wrapped(|ui| {
        for id in first.iter().chain(&rest) {
            if let Some((label, tab)) = card_info(id, s) {
                if shortcut(ui, &label) {
                    nav = Some(tab);
                }
            }
        }
    });
    if let Some(t) = nav {
        app.go(t);
    }
}

const CATALOG: [&str; 8] = [
    "music",
    "video",
    "transcribe",
    "converter",
    "queue",
    "folders",
    "games",
    "songs",
];

fn card_info(id: &str, s: &crate::ui::i18n::Strings) -> Option<(String, Tab)> {
    Some(match id {
        "music" => (format!("\u{e340}  {}", s.nav_music), Tab::Music),
        "video" => (format!("\u{e8c2}  {}", s.nav_video), Tab::Video),
        "transcribe" => (s.transcribe.to_string(), Tab::Video),
        "converter" => (format!("\u{e83c}  {}", s.nav_converter), Tab::Converter),
        "queue" => (format!("\u{e20c}  {}", s.nav_queue), Tab::Queue),
        "folders" => (format!("\u{e24a}  {}", s.nav_folders), Tab::Folders),
        "games" => (format!("{}  {}", ic::GAME_CONTROLLER, s.nav_games), Tab::Games),
        "songs" => (format!("{}  {}", ic::MUSIC_NOTES, s.nav_songs), Tab::Songs),
        _ => return None,
    })
}

fn edit_shortcuts(app: &mut App, ui: &mut egui::Ui, s: &crate::ui::i18n::Strings, pt: bool) {
    let mut do_save = false;
    let cards = app.config.home_cards.clone();
    let n = cards.len();
    for (i, id) in cards.iter().enumerate() {
        let Some((label, _)) = card_info(id, s) else {
            continue;
        };
        ui.horizontal(|ui| {
            let pinned = app.config.home_pinned.contains(id);
            let star = if pinned { ic::PUSH_PIN_SLASH } else { ic::PUSH_PIN };
            let col = if pinned { theme::accent() } else { theme::text_faint() };
            if ui
                .add(
                    egui::Button::new(egui::RichText::new(star).color(col))
                        .fill(egui::Color32::TRANSPARENT),
                )
                .on_hover_text(if pt { "Fixar" } else { "Pin" })
                .clicked()
            {
                if pinned {
                    app.config.home_pinned.retain(|c| c != id);
                } else {
                    app.config.home_pinned.push(id.clone());
                }
                do_save = true;
            }
            ui.add_sized(
                egui::vec2(220.0, 24.0),
                egui::Label::new(egui::RichText::new(label).color(theme::text())),
            );
            if ui.add(theme::ghost_button("\u{e13c}")).clicked() && i > 0 {
                app.config.home_cards.swap(i, i - 1);
                do_save = true;
            }
            if ui.add(theme::ghost_button("\u{e136}")).clicked() && i + 1 < n {
                app.config.home_cards.swap(i, i + 1);
                do_save = true;
            }
            if ui.add(theme::ghost_button("\u{e4f6}")).clicked() {
                app.config.home_cards.retain(|c| c != id);
                app.config.home_pinned.retain(|c| c != id);
                do_save = true;
            }
        });
    }

    let hidden: Vec<&str> = CATALOG
        .iter()
        .copied()
        .filter(|c| !app.config.home_cards.iter().any(|x| x == c))
        .collect();
    if !hidden.is_empty() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(if pt { "Adicionar:" } else { "Add:" })
                .color(theme::text_faint())
                .size(12.0),
        );
        ui.horizontal_wrapped(|ui| {
            for id in hidden {
                if let Some((label, _)) = card_info(id, s) {
                    if ui.add(theme::ghost_button(&format!("\u{e3d4} {}", label))).clicked() {
                        app.config.home_cards.push(id.to_string());
                        do_save = true;
                    }
                }
            }
        });
    }

    if do_save {
        app.config.save();
    }
}

fn shortcut(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label).color(theme::text()).size(15.0),
        )
        .fill(theme::bg_card())
        .corner_radius(egui::CornerRadius::same(10))
        .min_size(egui::vec2(175.0, 52.0)),
    )
    .clicked()
}

fn render_recents(app: &mut App, ui: &mut egui::Ui, recents: &[HistoryEntry]) {
    let pt = app.config.lang == Lang::Pt;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        for entry in recents {
            if theme::list_row(ui, ic::PLAY, &entry.title, &widgets::when(&entry.created_at, pt)).clicked() {
                app.open_media(&entry.file_path);
            }
        }
    });
}
