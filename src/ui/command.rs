
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::config::settings::Theme;

#[derive(Clone, Copy)]
pub enum Cmd {
    Go(Tab),
    UpdateYtdlp,
    OpenDownloads,
    ToggleTheme,
    ClearTemp,
    PlayTrack(i64),
    OpenPlaylist(i64),
}

pub fn all_commands(pt: bool) -> Vec<(String, Cmd)> {
    let go = |icon: &str, name: &str, tab: Tab| (format!("{}  {}", icon, name), Cmd::Go(tab));
    let mut cmds = vec![
        go("\u{e2c2}", if pt { "Início" } else { "Home" }, Tab::Home),
        go("\u{e340}", if pt { "Baixar Música" } else { "Download Music" }, Tab::Music),
        go("\u{e8c2}", if pt { "Baixar Vídeo" } else { "Download Video" }, Tab::Video),
        go("\u{e83c}", "Converter", Tab::Converter),
        go("\u{e198}", if pt { "Fila de downloads" } else { "Download queue" }, Tab::Queue),
        go(ic::MUSIC_NOTES, if pt { "Músicas" } else { "Songs" }, Tab::Songs),
        go(ic::HEART, if pt { "Curtidas" } else { "Liked" }, Tab::Liked),
        go(ic::PLAYLIST, "Playlists", Tab::Playlists),
        go("\u{e24a}", if pt { "Pastas" } else { "Folders" }, Tab::Folders),
        go("\u{e26e}", if pt { "Sincronizar Jogos" } else { "Sync to Games" }, Tab::Games),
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
    ];
    cmds.retain(|(_, cmd)| match cmd {
        Cmd::Go(tab) => tab.visible(),
        _ => true,
    });
    cmds
}

/// Músicas e playlists que batem com a busca, para tocar direto da paleta.
pub fn library_matches(app: &App, query: &str) -> Vec<(String, Cmd)> {
    use crate::music::import::fold;
    const MAX: usize = 8;
    let q = fold(query);
    if q.is_empty() {
        return Vec::new();
    }
    let playlists = app
        .music
        .playlists
        .iter()
        .filter(|p| fold(&p.name).contains(&q))
        .take(4)
        .map(|p| (format!("{}  {}", ic::PLAYLIST, p.name), Cmd::OpenPlaylist(p.id)));
    let tracks = app
        .music
        .tracks
        .iter()
        .filter(|t| crate::ui::library_tab::matches(t, &q))
        .take(MAX)
        .map(|t| {
            let by = if t.artist.is_empty() { String::new() } else { format!(" — {}", t.artist) };
            (format!("{}  {}{by}", ic::PLAY, t.title), Cmd::PlayTrack(t.id))
        });
    playlists.chain(tracks).collect()
}

pub fn run(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::Go(tab) => app.go(tab),
        Cmd::PlayTrack(id) => {
            let all = app.music.tracks.iter().map(|t| t.id).collect();
            let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
            app.music.play(id, all, if pt { "Biblioteca" } else { "Library" });
        }
        Cmd::OpenPlaylist(id) => crate::ui::library_tab::open_playlist(app, id),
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
                Cmd::PlayTrack(_) | Cmd::OpenPlaylist(_) => unreachable!("só na busca"),
            }
        }
        assert!(gos > 0, "paleta deve navegar para abas");
        assert!(upd && open && theme && temp, "todas as ações devem estar na paleta");
    }
}
