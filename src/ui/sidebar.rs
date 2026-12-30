//! Barra lateral: navegação em grupos, playlists e rodapé.

use egui::{Align2, CornerRadius, FontId, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::{self, CoverRef, tr};

const WIDTH: f32 = 228.0;

pub fn render(app: &mut App, root: &mut Ui) {
    let pt = app.config.lang == Lang::Pt;
    egui::Panel::left("sidebar")
        .resizable(false)
        .exact_size(WIDTH)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(app.surface(theme::bg_sidebar()))
                .inner_margin(egui::Margin { left: 12, right: 12, top: 14, bottom: 10 }),
        )
        .show(root, |ui| {
            let full = ui.max_rect();
            let top = Rect::from_min_max(full.min - vec2(12.0, 14.0), pos2(full.max.x + 12.0, full.min.y + 40.0));
            crate::ui::titlebar::drag_zone(ui, top);
            header(app, ui, pt);
            // O rodapé é reservado antes da navegação: assim ele sempre cabe e a
            // lista rola dentro do que sobrar.
            egui::Panel::bottom("sidebar_footer")
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add_space(6.0);
                    storage(ui, app, pt);
                    credit(ui, app, pt);
                });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                navigation(app, ui, pt);
            });
        });
}

fn header(app: &mut App, ui: &mut Ui, pt: bool) {
    if app.brand_texture.is_none() {
        app.brand_texture = crate::app::load_brand_texture(ui.ctx());
        app.wordmark_texture = crate::app::load_wordmark_texture(ui.ctx());
    }
    // Altura fixa: numa linha que cresce com o conteúdo, a lupa, mais alta que a
    // marca, ficava centralizada mais embaixo que ela.
    let row = vec2(ui.available_width(), 32.0);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(row.y);
        ui.spacing_mut().item_spacing.x = 10.0;
        // Alinha a marca com os ícones do menu, longe da beira da janela.
        ui.add_space(12.0);
        // A forma é da marca, a cor é do tema.
        for (tex, h, color) in [
            (&app.brand_texture, 28.0, theme::accent_text()),
            (&app.wordmark_texture, 17.0, theme::text()),
        ] {
            let Some(tex) = tex else { continue };
            let [tw, th] = tex.resolution();
            let size = vec2(h * tw as f32 / th.max(1) as f32, h);
            ui.add(egui::Image::from_texture((tex.id(), size)).tint(color).alt_text(brand!()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if theme::icon_button(ui, ic::MAGNIFYING_GLASS, 17.0, false, tr(pt, "Buscar (Ctrl+K)", "Search (Ctrl+K)")).clicked() {
                app.cmd_palette_open = true;
                app.cmd_query.clear();
            }
        });
    });
    ui.add_space(4.0);
}

fn group(ui: &mut Ui, label: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new(label).font(theme::bold_id(12.0)).color(theme::text_faint()));
    });
    ui.add_space(2.0);
}

fn navigation(app: &mut App, ui: &mut Ui, pt: bool) {
    let s = crate::ui::i18n::s(app.config.lang);
    item(app, ui, ic::HOUSE, s.nav_home, Tab::Home);
    group(ui, tr(pt, "Baixar", "Download"));
    item(app, ui, ic::MUSIC_NOTES_PLUS, s.nav_music, Tab::Music);
    item(app, ui, ic::FILM_STRIP, s.nav_video, Tab::Video);
    item(app, ui, ic::DOWNLOAD_SIMPLE, s.nav_queue, Tab::Queue);

    group(ui, tr(pt, "Biblioteca", "Library"));
    item(app, ui, ic::MUSIC_NOTES, s.nav_songs, Tab::Songs);
    item(app, ui, ic::HEART, s.nav_liked, Tab::Liked);
    item(app, ui, ic::PLAYLIST, "Playlists", Tab::Playlists);
    pinned(app, ui);

    group(ui, tr(pt, "Ferramentas", "Tools"));
    item(app, ui, ic::ARROWS_CLOCKWISE, s.nav_converter, Tab::Converter);
    item(app, ui, ic::FOLDER, s.nav_folders, Tab::Folders);
    item(app, ui, ic::GAME_CONTROLLER, s.nav_games, Tab::Games);
    item(app, ui, ic::CLOUD, s.nav_cloud, Tab::Cloud);
    item(app, ui, ic::TROPHY, s.nav_achievements, Tab::Achievements);
    ui.add_space(12.0);
    item(app, ui, ic::GEAR_SIX, s.nav_settings, Tab::Settings);
    item(app, ui, ic::QUESTION, s.nav_help, Tab::Help);
}

fn item(app: &mut App, ui: &mut Ui, icon: &str, label: &str, tab: Tab) {
    if !tab.visible() {
        return;
    }
    // Com uma playlist aberta, quem fica marcada é ela, não "Playlists".
    let inside = tab == Tab::Playlists && app.lib.open_playlist.is_some();
    let r = theme::nav_item(ui, icon, label, app.active_tab == tab && !inside);
    if r.clicked() {
        app.go(tab);
    }
    let pt = app.config.lang == Lang::Pt;
    egui::Popup::context_menu(&r).show(|ui| {
        ui.set_min_width(190.0);
        let open = tr(pt, "Abrir em nova janela", "Open in a new window");
        if crate::ui::library_tab::menu_item(ui, ic::APP_WINDOW, open) && !app.detached.contains(&tab) {
            app.detached.push(tab);
        }
    });
}

/// Só as fixadas, na ordem em que foram fixadas. As outras ficam na tela Playlists.
fn pinned(app: &mut App, ui: &mut Ui) {
    let mut list: Vec<_> = app.music.playlists.iter().filter(|p| p.pinned_at > 0).cloned().collect();
    list.sort_by_key(|p| p.pinned_at);
    for pl in &list {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let on = app.active_tab == Tab::Playlists && app.lib.open_playlist == Some(pl.id);
            let hot = resp.hovered() || resp.has_focus();
            if on || hot {
                let bg = if on { theme::accent_soft() } else { theme::bg_card_hover() };
                ui.painter().rect_filled(rect, CornerRadius::same(theme::widget_rounding()), bg);
            }
            let first = app.music.playlist_ids(pl.id).first().and_then(|t| app.music.track(*t));
            let cover = CoverRef::playlist(pl, first);
            let art = Rect::from_center_size(pos2(rect.min.x + 21.0, rect.center().y), Vec2::splat(24.0));
            widgets::paint_cover(ui, &mut app.music.covers, art, theme::radius::SM, &cover);
            let color = if on { theme::accent_text() } else if hot { theme::text() } else { theme::text_muted() };
            let g = theme::elided(ui.painter(), &pl.name, FontId::proportional(13.0), color, rect.width() - 50.0);
            ui.painter().galley(pos2(rect.min.x + 41.0, rect.center().y - g.size().y / 2.0), g, color);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &pl.name));
        if resp.clicked() {
            crate::ui::library_tab::open_playlist(app, pl.id);
        }
        if resp.double_clicked() {
            let ids = app.music.playlist_ids(pl.id).to_vec();
            app.music.play_all(ids, &pl.name);
        }
        egui::Popup::context_menu(&resp).show(|ui| crate::ui::library_tab::playlist_menu(app, ui, pl.id, &pl.name));
    }
}

fn storage(ui: &mut Ui, app: &App, pt: bool) {
    let (free, total) = disk_usage(&app.config.default_download_dir);
    let used = if total > 0 { ((total - free) as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let free = crate::download::engine::format_size(free);
    let text = if pt { format!("{free} livres") } else { format!("{free} free") };
    ui.painter().text(inner.left_top() + vec2(0.0, 4.0), Align2::LEFT_TOP, text, FontId::proportional(12.0), theme::text_muted());
    let line = Rect::from_min_size(pos2(inner.min.x, rect.max.y - 9.0), vec2(inner.width(), 4.0));
    ui.painter().rect_filled(line, 2.0, theme::bg_card_hover());
    let fill = if used > 0.95 { theme::danger() } else { theme::accent() };
    ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(line.width() * used, 4.0)), 2.0, fill);
    let tip = if pt { "usados no disco dos downloads" } else { "used on the downloads disk" };
    resp.on_hover_text(format!("{:.0}% {tip}", used * 100.0));
}

fn disk_usage(folder: &std::path::Path) -> (i64, i64) {
    let Some(p) = folder.ancestors().find(|p| p.exists()) else { return (0, 0) };
    (fs2::available_space(p).unwrap_or(0) as i64, fs2::total_space(p).unwrap_or(0) as i64)
}

fn credit(ui: &mut Ui, app: &mut App, pt: bool) {
    const URL: &str = "https://lumenconnection.com.br/";
    if app.connection_texture.is_none() {
        app.connection_texture = crate::app::load_connection_texture(ui.ctx());
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::widget_rounding()), theme::bg_card_hover());
    }
    let c = pos2(rect.min.x + 22.0, rect.center().y);
    match &app.connection_texture {
        Some(tex) => widgets::paint_disc(ui.painter(), c, 12.0, tex.id(), 0.0),
        None => {
            ui.painter().circle_filled(c, 12.0, theme::accent());
        }
    }
    let line = |dy: f32, s: &str, size: f32, color| {
        ui.painter().text(pos2(rect.min.x + 42.0, c.y + dy), Align2::LEFT_CENTER, s, FontId::proportional(size), color);
    };
    line(-8.0, "Lumen Connection", 13.0, theme::text());
    let color = if hot { theme::accent_text() } else { theme::text_muted() };
    line(8.0, tr(pt, "Conheça-nos", "Get to know us"), 11.5, color);
    if resp.clicked() {
        open::that(URL).ok();
    }
    resp.on_hover_text(URL);
}
