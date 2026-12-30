
use egui_phosphor::regular as ic;
use egui::{Align2, CornerRadius, FontId, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::app::{App, Tab};
use crate::config::settings::Theme;
use crate::music::artists;
use crate::music::import::fold;
use crate::music::smart::Smart;
use crate::ui::i18n::Lang;
use crate::ui::library_tab;
use crate::ui::theme;
use crate::ui::widgets::{self, CoverRef, tr};

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Go(Tab),
    UpdateYtdlp,
    OpenDownloads,
    ToggleTheme,
    ClearTemp,
    Mini,
    News,
    Care,
    PlayTrack(i64),
    OpenPlaylist(i64),
    OpenRule(i64),
    OpenSmart(Smart),
    OpenArtist(String),
    /// Toca a partir de um verso.
    PlayLyric(i64, i64),
}

pub fn all_commands(pt: bool) -> Vec<(String, Cmd)> {
    let go = |icon: &str, name: &str, tab: Tab| (format!("{}  {}", icon, name), Cmd::Go(tab));
    let mut cmds = vec![
        go("\u{e2c2}", if pt { "Início" } else { "Home" }, Tab::Home),
        go("\u{e340}", if pt { "Baixar música" } else { "Download music" }, Tab::Music),
        go("\u{e8c2}", if pt { "Baixar vídeo" } else { "Download video" }, Tab::Video),
        go("\u{e83c}", "Converter", Tab::Converter),
        go("\u{e198}", if pt { "Fila de downloads" } else { "Download queue" }, Tab::Queue),
        go(ic::MUSIC_NOTES, if pt { "Músicas" } else { "Songs" }, Tab::Songs),
        go(ic::HEART, if pt { "Curtidas" } else { "Liked" }, Tab::Liked),
        go(ic::PLAYLIST, "Playlists", Tab::Playlists),
        go("\u{e24a}", if pt { "Pastas" } else { "Folders" }, Tab::Folders),
        go("\u{e26e}", if pt { "Sincronizar jogos" } else { "Sync to games" }, Tab::Games),
        go("\u{e1aa}", if pt { "Nuvem" } else { "Cloud" }, Tab::Cloud),
        go("\u{e67e}", if pt { "Conquistas" } else { "Achievements" }, Tab::Achievements),
        go("\u{e272}", if pt { "Configurações" } else { "Settings" }, Tab::Settings),
        go("\u{e3e8}", if pt { "Ajuda" } else { "Help" }, Tab::Help),
        go(ic::CHART_BAR, if pt { "Retrospectiva" } else { "Recap" }, Tab::Recap),
        (
            format!("\u{e52e}  {}", if pt { "Atualizar yt-dlp" } else { "Update yt-dlp" }),
            Cmd::UpdateYtdlp,
        ),
        (
            format!("\u{e256}  {}", if pt { "Abrir pasta de downloads" } else { "Open downloads folder" }),
            Cmd::OpenDownloads,
        ),
        (
            format!("\u{e18c}  {}", if pt { "Alternar tema claro/escuro" } else { "Toggle light/dark theme" }),
            Cmd::ToggleTheme,
        ),
        (
            format!("\u{ec54}  {}", if pt { "Limpar arquivos temporários" } else { "Clear temp files" }),
            Cmd::ClearTemp,
        ),
        (format!("{}  Mini player", ic::PICTURE_IN_PICTURE), Cmd::Mini),
        (format!("{}  {}", ic::NEWSPAPER, if pt { "Novidades desta versão" } else { "What's new" }), Cmd::News),
        (format!("{}  {}", ic::CHECK_SQUARE, if pt { "Pendências da biblioteca" } else { "Library to-dos" }), Cmd::Care),
    ];
    cmds.retain(|(_, cmd)| match cmd {
        Cmd::Go(tab) => tab.visible(),
        _ => true,
    });
    cmds
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    Artists,
    Songs,
    Playlists,
    Lyrics,
    Actions,
}

pub struct Hit {
    pub group: Group,
    pub title: String,
    pub sub: String,
    /// Sem capa, é uma ação: mostra só o ícone.
    cover: Option<CoverRef>,
    icon: String,
    pub cmd: Cmd,
}

/// O que bate com a busca, em grupos. Sem nada escrito, só as ações.
pub fn search(app: &App, query: &str) -> Vec<Hit> {
    let p = app.config.lang == Lang::Pt;
    let q = fold(query);
    let words = |hay: &str| q.split(' ').all(|w| hay.contains(w));
    let mut out = Vec::new();
    if !q.is_empty() {
        let mut found: Vec<_> = app.music.artists.list.iter().filter(|a| words(&a.key)).collect();
        // Quem começa pelo que foi escrito vem antes; depois, quem tem mais músicas.
        found.sort_by_key(|a| (!a.key.starts_with(&q), std::cmp::Reverse(a.count())));
        out.extend(found.into_iter().take(4).map(|a| Hit {
            group: Group::Artists,
            title: a.name.clone(),
            sub: widgets::summary(p, a.count(), 0),
            cover: Some(library_tab::artist_cover(app, a)),
            icon: String::new(),
            cmd: Cmd::OpenArtist(a.name.clone()),
        }));
        let mut songs: Vec<_> = app.music.tracks.iter().filter(|t| library_tab::matches(t, &q)).collect();
        songs.sort_by_cached_key(|t| {
            let title = artists::key(&t.title);
            (!title.starts_with(&q), !title.contains(&q), std::cmp::Reverse(t.play_count))
        });
        out.extend(songs.into_iter().take(8).map(|t| Hit {
            group: Group::Songs,
            title: t.title.clone(),
            sub: widgets::artist_label(t, p).to_string(),
            cover: Some(CoverRef::track(t)),
            icon: String::new(),
            cmd: Cmd::PlayTrack(t.id),
        }));
        let playlist = |title: &str, sub, cover, cmd| Hit {
            group: Group::Playlists,
            title: title.to_string(),
            sub,
            cover: Some(cover),
            icon: String::new(),
            cmd,
        };
        let auto = tr(p, "Automática", "Automatic");
        out.extend(app.music.playlists.iter().filter(|x| words(&fold(&x.name))).take(4).map(|x| {
            let first = app.music.playlist_ids(x.id).first().and_then(|t| app.music.track(*t));
            playlist(&x.name, widgets::summary(p, x.count, x.duration_ms), CoverRef::playlist(x, first), Cmd::OpenPlaylist(x.id))
        }));
        out.extend(app.music.rule_lists.iter().filter(|x| words(&fold(&x.name))).take(3).map(|x| {
            playlist(&x.name, auto.into(), crate::ui::rules_ui::cover(app, x.id), Cmd::OpenRule(x.id))
        }));
        out.extend(Smart::ALL.iter().filter(|s| words(&fold(library_tab::smart_name(**s, p)))).map(|s| {
            playlist(library_tab::smart_name(*s, p), auto.into(), library_tab::smart_cover(*s), Cmd::OpenSmart(*s))
        }));
        out.extend(app.music.find_in_lyrics(query, 5).into_iter().filter_map(|(id, line)| {
            let t = app.music.track(id)?;
            Some(Hit {
                group: Group::Lyrics,
                title: format!("“{}”", line.text.trim()),
                sub: widgets::track_line(t),
                cover: Some(CoverRef::track(t)),
                icon: String::new(),
                cmd: Cmd::PlayLyric(id, line.at_ms.unwrap_or(0)),
            })
        }));
    }
    for (label, cmd) in all_commands(p) {
        let (icon, name) = label.split_once("  ").unwrap_or(("", &label));
        if q.is_empty() || words(&fold(name)) {
            out.push(Hit { group: Group::Actions, title: name.into(), sub: String::new(), cover: None, icon: icon.into(), cmd });
        }
    }
    out
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    if !app.cmd_palette_open {
        return;
    }
    let p = app.config.lang == Lang::Pt;
    let hits = search(app, &app.cmd_query);
    let mut chosen = None;
    let mut close = false;
    let screen = ctx.content_rect();
    let width = 520.0f32.min(screen.width() - 60.0);
    let m = theme::modal(ctx, egui::Id::unique("busca")).area(
        egui::Modal::default_area(egui::Id::unique("busca")).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0f32.min(screen.height() * 0.1))),
    );
    let m = m.show(ctx, |ui| {
        ui.set_width(width);
        // As setas andam na lista, não no texto.
        let mut moved = false;
        ui.input_mut(|i| {
            for (k, by) in [(Key::ArrowDown, 1), (Key::ArrowUp, hits.len().max(1) - 1)] {
                while i.consume_key(Modifiers::NONE, k) {
                    app.cmd_at = (app.cmd_at + by) % hits.len().max(1);
                    moved = true;
                }
            }
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                chosen = hits.get(app.cmd_at).map(|h| h.cmd.clone());
            }
        });
        let hint = tr(p, "Buscar música, artista, trecho da letra ou ação…", "Search songs, artists, lyrics or actions…");
        let field = ui.add(
            egui::TextEdit::singleline(&mut app.cmd_query)
                .hint_text(format!("{}  {hint}", ic::MAGNIFYING_GLASS))
                .desired_width(f32::INFINITY)
                .font(FontId::proportional(16.0))
                // O respiro da direita é do botão de fechar.
                .margin(egui::Margin { left: 12, right: 44, top: 10, bottom: 10 }),
        );
        field.request_focus();
        let spot = Rect::from_center_size(pos2(field.rect.max.x - 22.0, field.rect.center().y), Vec2::splat(30.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| {
            close = theme::icon_button(ui, ic::X, 16.0, false, tr(p, "Fechar (Esc)", "Close (Esc)")).clicked();
        });
        if field.changed() {
            app.cmd_at = 0;
        }
        ui.add_space(4.0);
        let height = (screen.height() - 230.0).clamp(140.0, 460.0);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut group = None;
            for (i, h) in hits.iter().enumerate() {
                if group != Some(h.group) {
                    group = Some(h.group);
                    ui.add_space(if i == 0 { 0.0 } else { 8.0 });
                    theme::section_label(
                        ui,
                        match h.group {
                            Group::Artists => tr(p, "Artistas", "Artists"),
                            Group::Songs => tr(p, "Músicas", "Songs"),
                            Group::Playlists => "Playlists",
                            Group::Lyrics => tr(p, "Na letra", "In the lyrics"),
                            Group::Actions => tr(p, "Ações", "Actions"),
                        },
                    );
                }
                let r = row(app, ui, h, i == app.cmd_at);
                if i == app.cmd_at && moved {
                    r.scroll_to_me(None);
                }
                if r.clicked() {
                    chosen = Some(h.cmd.clone());
                }
            }
            if hits.is_empty() {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr(p, "Nada encontrado", "Nothing found")).color(theme::text_muted()));
            }
        });
    });
    if let Some(cmd) = chosen {
        app.cmd_palette_open = false;
        app.cmd_query.clear();
        app.cmd_at = 0;
        run(app, cmd);
    } else if close || m.should_close() {
        app.cmd_palette_open = false;
    }
}

fn row(app: &mut App, ui: &mut Ui, h: &Hit, selected: bool) -> egui::Response {
    let tall = h.cover.is_some();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if tall { 48.0 } else { 34.0 }), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if selected || resp.hovered() {
        let fill = if selected { theme::accent_soft() } else { theme::bg_card_hover() };
        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::SM), fill);
    }
    let cy = rect.center().y;
    let x = match &h.cover {
        Some(c) => {
            let art = Rect::from_center_size(pos2(rect.min.x + 28.0, cy), Vec2::splat(38.0));
            widgets::paint_cover(ui, &mut app.music.covers, art, theme::radius::SM, c);
            art.max.x + 12.0
        }
        None => {
            theme::paint_icon(ui.painter(), pos2(rect.min.x + 28.0, cy), &h.icon, FontId::proportional(18.0), theme::text_muted());
            rect.min.x + 59.0
        }
    };
    let w = rect.max.x - x - 10.0;
    let g = theme::elided(ui.painter(), &h.title, theme::bold_id(14.0), theme::text(), w);
    let y = if h.sub.is_empty() { cy - g.size().y / 2.0 } else { cy - 18.0 };
    ui.painter().galley(pos2(x, y), g, theme::text());
    if !h.sub.is_empty() {
        let g = theme::elided(ui.painter(), &h.sub, FontId::proportional(12.0), theme::text_muted(), w);
        ui.painter().galley(pos2(x, cy + 1.0), g, theme::text_muted());
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &h.title));
    resp
}

pub fn run(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::Go(tab) => app.go(tab),
        Cmd::PlayTrack(id) => {
            let all = app.music.tracks.iter().map(|t| t.id).collect();
            let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
            app.music.play(id, all, if pt { "Biblioteca" } else { "Library" });
        }
        Cmd::PlayLyric(id, at) => {
            run(app, Cmd::PlayTrack(id));
            // Um pouco antes, para o verso não entrar cortado.
            if at > 2500 {
                app.music.seek(at as u64 - 1500);
            }
            app.player_ui.lyrics_tab = true;
        }
        Cmd::Care => crate::ui::care_ui::open(app),
        Cmd::Mini => crate::ui::mini::toggle(app),
        Cmd::News => crate::ui::news::open(app),
        Cmd::OpenPlaylist(id) => library_tab::open_playlist(app, id),
        Cmd::OpenRule(id) => crate::ui::rules_ui::open(app, id),
        Cmd::OpenSmart(s) => {
            app.go(Tab::Playlists);
            app.lib.open_smart = Some(s);
        }
        Cmd::OpenArtist(name) => library_tab::open_group(app, library_tab::View::Artists, name),
        Cmd::UpdateYtdlp => {
            app.active_tab = Tab::Settings;
            crate::ui::settings_tab::start_update(app);
        }
        Cmd::OpenDownloads => {
            std::fs::create_dir_all(&app.config.default_download_dir).ok();
            open::that(&app.config.default_download_dir).ok();
        }
        Cmd::ToggleTheme => {
            let new = if !app.config.is_dark(app.system_is_dark()) {
                Theme::Dark
            } else {
                Theme::Light
            };
            app.config.theme = new;
            app.config.save();
            app.restyle = true;
        }
        Cmd::ClearTemp => app.clear_temp_files_toast(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_has_same_commands_in_both_languages() {
        let pt = all_commands(true);
        let en = all_commands(false);
        assert_eq!(pt.len(), en.len());
        assert!(!pt.is_empty());
        assert!(
            pt.iter().zip(&en).any(|((a, _), (b, _))| a != b),
            "os rótulos traduzidos devem diferir entre os idiomas"
        );
    }

    #[test]
    fn palette_only_lists_visible_tabs_and_has_actions() {
        let cmds = all_commands(true);
        assert!(cmds.iter().all(|(label, _)| !label.trim().is_empty()));
        let mut gos = 0;
        let (mut upd, mut open, mut theme, mut temp) = (false, false, false, false);
        for (_, cmd) in &cmds {
            match cmd {
                Cmd::Go(tab) => {
                    assert!(tab.visible(), "aba invisível não pode aparecer na paleta");
                    gos += 1;
                }
                Cmd::UpdateYtdlp => upd = true,
                Cmd::OpenDownloads => open = true,
                Cmd::ToggleTheme => theme = true,
                Cmd::ClearTemp => temp = true,
                Cmd::Mini | Cmd::News | Cmd::Care => {}
                Cmd::PlayTrack(_) | Cmd::PlayLyric(..) | Cmd::OpenPlaylist(_) | Cmd::OpenRule(_) | Cmd::OpenSmart(_) | Cmd::OpenArtist(_) => unreachable!("só na busca"),
            }
        }
        assert!(gos > 0, "paleta deve navegar para abas");
        assert!(upd && open && theme && temp, "todas as ações devem estar na paleta");
    }
}
