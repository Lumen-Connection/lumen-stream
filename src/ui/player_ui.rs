//! Player na tela: barra de baixo, painel "A seguir / Letra" e tela cheia.

use std::time::{Duration, Instant};

use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::music::clip::ClipVideo;
use crate::music::playqueue::Repeat;
use crate::music::scan::LyricLine;
use crate::ui::{clip_finder, cover_page, palettes};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::{menu_item, open_artist_of, track_context_menu};
use crate::ui::theme::{self, radius};
use crate::ui::widgets::{self, CoverRef, tr};

pub const BAR_H: f32 = 82.0;
const PANEL_W: f32 = 320.0;
/// Com menos que isto, o painel lateral não divide a janela: ocupa o centro.
const PANEL_MIN_WINDOW: f32 = 1040.0;

#[derive(Default)]
pub struct PlayerUi {
    /// Posição enquanto o usuário arrasta a barra, de 0 a 1.
    seeking: Option<f32>,
    pub lyrics_tab: bool,
    pub fullscreen: bool,
    drag: Option<(usize, usize)>,
    /// Linha da letra que já está centralizada, para não brigar com a rolagem.
    lyric_line: Option<(i64, usize)>,
    /// Música cuja letra já se procurou.
    asked: Option<i64>,
    /// Imagem do clipe. Só existe enquanto a tela cheia o mostra.
    clip: Option<Screen>,
}

struct Screen {
    video: ClipVideo,
    texture: Option<egui::TextureHandle>,
}

impl Drop for Screen {
    fn drop(&mut self) {
        let s = self.video.stats;
        crate::applog::info(&format!(
            "clipe: {} quadros mostrados, {} pulados, {} recomeços",
            s.shown, s.skipped, s.restarts
        ));
    }
}

impl PlayerUi {
    /// Fora da tela cheia o som segue, mas ninguém vê o vídeo: não o decodifica.
    pub fn stop_clip_video(&mut self) {
        self.clip = None;
    }
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

// ---------------------------------------------------------------- controles

/// Ícones ao lado do botão de tocar: (aleatório e repetir, anterior e próxima).
fn transport_icons(big: f32) -> (f32, f32) {
    let small = big * 0.42;
    (small, small + 3.0)
}

/// Aleatório, anterior, tocar, próxima, repetir.
fn transport(app: &mut App, ui: &mut Ui, big: f32) {
    let p = pt(app);
    let (small, skip) = transport_icons(big);
    let shuffle = app.music.queue.shuffle;
    if theme::icon_button(ui, ic::SHUFFLE, small, shuffle, tr(p, "Ordem aleatória", "Shuffle")).clicked() {
        app.music.queue.set_shuffle(!shuffle);
        app.music.save();
    }
    if theme::icon_button(ui, ic::SKIP_BACK, skip, false, tr(p, "Anterior (Ctrl+←)", "Previous (Ctrl+←)")).clicked() {
        app.music.prev();
    }
    let playing = app.music.is_playing();
    let tip = if playing { tr(p, "Pausar (espaço)", "Pause (space)") } else { tr(p, "Tocar (espaço)", "Play (space)") };
    ui.add_enabled_ui(app.music.can_play(), |ui| {
        if widgets::play_button(ui, big, playing, tip).clicked() {
            app.music.toggle();
        }
    });
    if theme::icon_button(ui, ic::SKIP_FORWARD, skip, false, tr(p, "Próxima (Ctrl+→)", "Next (Ctrl+→)")).clicked() {
        app.music.next();
    }
    let repeat = app.music.queue.repeat;
    let (icon, tip) = match repeat {
        Repeat::Off => (ic::REPEAT, tr(p, "Repetir: desligado", "Repeat: off")),
        Repeat::All => (ic::REPEAT, tr(p, "Repetir: lista", "Repeat: all")),
        Repeat::One => (ic::REPEAT_ONCE, tr(p, "Repetir: esta música", "Repeat: this song")),
    };
    if theme::icon_button(ui, icon, small, repeat != Repeat::Off, tip).clicked() {
        app.music.queue.repeat = repeat.cycle();
        app.music.save();
    }
}

/// Barra de posição com os tempos dos dois lados. Só salta ao soltar.
fn seek_bar(app: &mut App, ui: &mut Ui, width: f32) {
    let p = pt(app);
    let dur = app.music.duration_ms();
    let frac = if dur > 0 { app.music.position_ms() as f32 / dur as f32 } else { 0.0 };
    let shown = app.player_ui.seeking.unwrap_or(frac);
    let skin = app.skin();
    let time = |ui: &mut Ui, ms: u64, align| {
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 16.0), Sense::hover());
        let at = if align == Align2::RIGHT_CENTER { r.right_center() } else { r.left_center() };
        ui.painter().text(at, align, widgets::clock(ms), FontId::proportional(12.0), theme::text_muted());
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        time(ui, (shown as f64 * dur as f64) as u64, Align2::RIGHT_CENTER);
        let label = tr(p, "Posição da música", "Song position");
        let (picked, released, bar) = widgets::thin_bar(ui, (width - 104.0).max(40.0), shown, label, skin);
        if let Some(f) = picked {
            app.player_ui.seeking = picked;
            let inset = if skin.is_some() && bar.width() >= 120.0 { crate::ui::skins::INSET } else { 0.0 };
            let x = bar.min.x + inset + (bar.width() - inset * 2.0) * f;
            // O viajante do tema é mais alto que a linha.
            let y = bar.min.y - if skin.is_some() { 10.0 } else { 0.0 };
            cover_page::time_bubble(ui, pos2(x, y), widgets::clock((f as f64 * dur as f64) as u64));
        }
        if released {
            if let Some(f) = app.player_ui.seeking.take() {
                app.music.seek((f as f64 * dur as f64) as u64);
            }
        }
        time(ui, dur, Align2::LEFT_CENTER);
    });
}

fn volume(app: &mut App, ui: &mut Ui, width: f32) {
    let p = pt(app);
    let v = if app.music.is_muted() { 0.0 } else { app.music.volume() };
    let icon = match v {
        0.0 => ic::SPEAKER_SIMPLE_X,
        v if v < 0.5 => ic::SPEAKER_SIMPLE_LOW,
        _ => ic::SPEAKER_SIMPLE_HIGH,
    };
    let b = theme::icon_button(ui, icon, 18.0, false, tr(p, "Silenciar", "Mute"));
    if b.clicked() {
        app.music.toggle_mute();
    }
    // A roda do mouse sobre o ícone ou a barra também ajusta.
    let mut area = b.rect;
    if width > 0.0 {
        let (picked, _, r) = widgets::thin_bar(ui, width, v, "Volume", None);
        if let Some(v) = picked {
            app.music.set_volume(v);
        }
        area = area.union(r);
    }
    if ui.rect_contains_pointer(area) {
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        if d != 0.0 {
            app.music.set_volume((app.music.volume() + d / 900.0).clamp(0.0, 1.0));
        }
    }
}

fn like_button(app: &mut App, ui: &mut Ui, size: f32) {
    let p = pt(app);
    let Some((id, liked)) = app.music.current().map(|t| (t.id, t.liked)) else { return };
    let tip = if liked { tr(p, "Descurtir", "Unlike") } else { tr(p, "Curtir", "Like") };
    if theme::icon_button(ui, ic::HEART, size, liked, tip).clicked() {
        app.music.toggle_like(id);
    }
}

fn sleep_button(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let left = app.music.sleep_at.map(|t| t.saturating_duration_since(Instant::now()).as_secs() / 60 + 1);
    let after = app.music.sleep_after_track;
    let tip = match left {
        None if after => tr(p, "Para no fim desta música", "Stops after this song").to_string(),
        Some(m) if p => format!("Para em {m} min"),
        Some(m) => format!("Stops in {m} min"),
        None => tr(p, "Timer para dormir", "Sleep timer").to_string(),
    };
    let b = theme::icon_button(ui, ic::MOON, 18.0, left.is_some() || after, &tip);
    egui::Popup::menu(&b).show(|ui| {
        ui.set_min_width(190.0);
        if menu_item(ui, ic::MUSIC_NOTE, tr(p, "No fim desta música", "After this song")) {
            app.music.sleep_after_track = true;
            app.music.sleep_at = None;
        }
        for m in [15u64, 30, 45, 60, 90] {
            if menu_item(ui, ic::TIMER, &format!("{m} min")) {
                app.music.sleep_at = Some(Instant::now() + Duration::from_secs(m * 60));
                app.music.sleep_after_track = false;
            }
        }
        if (left.is_some() || after) && menu_item(ui, ic::X, tr(p, "Desligar timer", "Turn off")) {
            app.music.sleep_at = None;
            app.music.sleep_after_track = false;
        }
    });
}

/// Título e artista numa linha só; o artista leva à página dele.
fn title_line(app: &mut App, ui: &mut Ui, width: f32) {
    let p = pt(app);
    let Some(t) = app.music.current().cloned() else { return };
    let (rect, line) = ui.allocate_exact_size(vec2(width, 19.0), Sense::click());
    let cy = rect.center().y;
    let g = theme::elided(ui.painter(), &t.title, theme::bold_id(14.0), theme::text(), width * 0.65);
    let x = rect.min.x + g.size().x + 10.0;
    ui.painter().galley(pos2(rect.min.x, cy - g.size().y / 2.0), g, theme::text());
    let artist = widgets::artist_label(&t, p);
    let g = theme::elided(ui.painter(), artist, FontId::proportional(13.0), theme::text_muted(), rect.max.x - x);
    let at = Rect::from_min_size(pos2(x, cy - g.size().y / 2.0), g.size());
    let link = ui.interact(at, ui.scope_id().with("artista"), Sense::click());
    let color = if link.hovered() { theme::text() } else { theme::text_muted() };
    ui.painter().galley_with_override_text_color(at.min, g, color);
    track_context_menu(app, &line, &t);
    track_context_menu(app, &link, &t);
    if link.clicked() {
        open_artist_of(app, &t);
    }
}

// --------------------------------------------------------------------- barra

pub fn render_bar(app: &mut App, root: &mut Ui) {
    if app.music.current().is_none() || app.player_ui.fullscreen {
        return;
    }
    let p = pt(app);
    egui::Panel::bottom("player")
        .exact_size(BAR_H)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(app.surface(theme::bg_sidebar())).inner_margin(egui::Margin::symmetric(18, 0)))
        .show(root, |ui| {
            let full = ui.max_rect();
            ui.painter().hline(full.x_range().expand(18.0), full.min.y, Stroke::new(1.0_f32, theme::border()));
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                transport(app, ui, 42.0);
                ui.add_space(12.0);

                let vol_w = if full.width() > 900.0 { 96.0 } else { 0.0 };
                // Em janela estreita o mini player fica no Ctrl+M e na busca.
                let mini = full.width() > 820.0;
                let right_w = if mini { 8.0 } else { 7.0 } * 36.0 + 8.0 + vol_w + if vol_w > 0.0 { 4.0 } else { 0.0 };
                let middle = (ui.available_width() - right_w - 16.0).max(150.0);
                ui.allocate_ui_with_layout(vec2(middle, BAR_H), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(middle);
                    let Some(t) = app.music.current().cloned() else { return };
                    let cover = CoverRef::track(&t);
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::click());
                    widgets::paint_cover(ui, &mut app.music.covers, r, radius::SM, &cover);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(radius::SM), Color32::from_black_alpha(120));
                        theme::paint_icon(ui.painter(), r.center(), ic::ARROWS_OUT_SIMPLE, FontId::proportional(20.0), Color32::WHITE);
                    }
                    track_context_menu(app, &resp, &t);
                    if resp.on_hover_text(tr(p, "Abrir em tela cheia", "Open full screen")).clicked() {
                        app.player_ui.fullscreen = true;
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        // O viajante do cenário é mais alto que a linha: ganha folga.
                        let gap = if app.skin().is_some() { 9.0 } else { 5.0 };
                        ui.spacing_mut().item_spacing.y = gap;
                        ui.add_space((BAR_H - 37.0 - gap) / 2.0);
                        let w = ui.available_width();
                        title_line(app, ui, w);
                        seek_bar(app, ui, w);
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if theme::icon_button(ui, ic::ARROWS_OUT_SIMPLE, 18.0, false, tr(p, "Tela cheia", "Full screen")).clicked() {
                        app.player_ui.fullscreen = true;
                    }
                    let tip = tr(p, "Mini player (Ctrl+M)", "Mini player (Ctrl+M)");
                    if mini && theme::icon_button(ui, ic::PICTURE_IN_PICTURE, 18.0, app.mini, tip).clicked() {
                        crate::ui::mini::toggle(app);
                    }
                    let open = app.config.queue_panel;
                    // Quem põe na fila por um menu vê aqui que entrou.
                    let icon = if app.just_queued(ui.ctx(), None) { ic::CHECK } else { ic::QUEUE };
                    if theme::icon_button(ui, icon, 18.0, open || icon == ic::CHECK, tr(p, "A seguir e letra", "Up next and lyrics")).clicked() {
                        app.config.queue_panel = !open;
                        app.config.save();
                    }
                    ui.allocate_ui_with_layout(
                        vec2(36.0 + vol_w + 4.0, BAR_H),
                        Layout::left_to_right(Align::Center),
                        |ui| volume(app, ui, vol_w),
                    );
                    let sound_on = app.config.sound.eq_on || app.config.sound.normalize;
                    let tip = tr(p, "Equalizador e volume", "Equalizer and volume");
                    if theme::icon_button(ui, ic::SLIDERS_HORIZONTAL, 18.0, sound_on, tip).clicked() {
                        app.go(Tab::Settings);
                        app.settings_section = crate::ui::settings_tab::Section::Sound;
                    }
                    sleep_button(app, ui);
                    like_button(app, ui, 18.0);
                    edit_button(app, ui, 18.0);
                });
            });
        });
}

fn edit_button(app: &mut App, ui: &mut Ui, size: f32) {
    let p = pt(app);
    let Some(path) = app.music.current().filter(|t| !t.missing).map(|t| t.path.clone()) else { return };
    if theme::icon_button(ui, ic::PENCIL_SIMPLE, size, false, tr(p, "Editar música e capa", "Edit song and cover")).clicked() {
        app.open_tag_editor(path);
    }
}

// ------------------------------------------------------------ painel lateral

/// O painel vai ao lado do conteúdo ou, em janela estreita, no lugar dele?
pub fn panel_covers_content(app: &App, ui: &Ui) -> bool {
    panel_open(app) && ui.ctx().content_rect().width() < PANEL_MIN_WINDOW
}

fn panel_open(app: &App) -> bool {
    app.config.queue_panel && app.music.current().is_some() && !app.player_ui.fullscreen
}

pub fn render_panel(app: &mut App, root: &mut Ui) {
    if !panel_open(app) || panel_covers_content(app, root) {
        return;
    }
    egui::Panel::right("a_seguir")
        .resizable(false)
        .exact_size(PANEL_W)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(app.surface(theme::bg_sidebar())).inner_margin(egui::Margin::symmetric(12, 14)))
        .show(root, |ui| {
            use crate::ui::titlebar;
            if !titlebar::is_fullscreen(ui.ctx()) {
                let full = ui.max_rect();
                titlebar::drag_zone(ui, Rect::from_min_size(full.min - vec2(12.0, 14.0), vec2(PANEL_W, titlebar::HEIGHT)));
                ui.add_space(titlebar::HEIGHT - 8.0);
            }
            panel_content(app, ui)
        });
}

pub fn panel_content(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    ui.horizontal(|ui| {
        for (lyrics, label) in [(false, tr(p, "A seguir", "Up next")), (true, tr(p, "Letra", "Lyrics"))] {
            if ui.add(theme::choice(label, app.player_ui.lyrics_tab == lyrics)).clicked() {
                app.player_ui.lyrics_tab = lyrics;
                app.player_ui.lyric_line = None;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !app.player_ui.fullscreen && theme::icon_button(ui, ic::CARET_LINE_RIGHT, 16.0, false, tr(p, "Esconder a fila", "Hide the queue")).clicked() {
                app.config.queue_panel = false;
                app.config.save();
            }
        });
    });
    ui.add_space(6.0);
    if app.player_ui.lyrics_tab {
        // Na tela cheia a letra divide o espaço com a capa e pode ser lida de longe.
        lyrics_view(app, ui, if app.player_ui.fullscreen { 23.0 } else { 17.0 });
    } else {
        queue_view(app, ui);
    }
}

enum QueueAct {
    PlayUser(usize),
    PlayNext(usize),
    Remove(usize),
    Move(usize, usize),
}

fn queue_view(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    /// Ninguém rola milhares de linhas aqui; a lista inteira está na biblioteca.
    const SHOWN: usize = 200;
    let user = app.music.queue.user.clone();
    let mut next = app.music.queue.upcoming();
    let total = next.len();
    next.truncate(SHOWN);
    let current = app.music.queue.current;
    let mut act = None;
    egui::ScrollArea::vertical().id_salt("fila").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        theme::section_label(ui, tr(p, "Tocando agora", "Now playing"));
        ui.add_space(4.0);
        if let Some(id) = current {
            queue_row(app, ui, id, "", Row::Current);
        }
        if !user.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                theme::section_label(ui, tr(p, "Sua fila", "Your queue"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new(tr(p, "Limpar", "Clear")).size(12.0).color(theme::text_muted()));
                    if ui.add(b.frame(false)).clicked() {
                        app.music.queue.user.clear();
                        app.music.save();
                    }
                });
            });
            let top = ui.cursor().min.y;
            let mut h = 1.0;
            for (i, id) in user.iter().enumerate() {
                let (r, remove) = queue_row(app, ui, *id, &format!("{}", i + 1), Row::User);
                h = r.rect.height() + 2.0;
                if remove {
                    act = Some(QueueAct::Remove(i));
                } else if r.clicked() {
                    act = Some(QueueAct::PlayUser(i));
                }
                if r.drag_started_by(egui::PointerButton::Primary) {
                    app.player_ui.drag = Some((i, i));
                }
            }
            if let (Some((from, _)), Some(at)) = (app.player_ui.drag, ui.input(|i| i.pointer.hover_pos())) {
                let to = ((at.y - top) / h).floor().clamp(0.0, user.len() as f32 - 1.0) as usize;
                app.player_ui.drag = Some((from, to));
                let y = top + (to + usize::from(to > from)) as f32 * h;
                ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(2.0_f32, theme::accent()));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if app.player_ui.drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
                let (from, to) = app.player_ui.drag.take().unwrap_or_default();
                act = Some(QueueAct::Move(from, to));
            }
        }
        if !next.is_empty() {
            ui.add_space(12.0);
            let name = &app.music.queue.context_name;
            let label = match (name.is_empty(), p) {
                (true, true) => "A seguir".to_string(),
                (true, false) => "Next up".to_string(),
                (false, true) => format!("A seguir, de {name}"),
                (false, false) => format!("Next from {name}"),
            };
            ui.add(egui::Label::new(RichText::new(label).font(theme::bold_id(12.0)).color(theme::text_muted())).truncate());
            for (i, id) in next.iter().enumerate() {
                let (r, _) = queue_row(app, ui, *id, &format!("{}", user.len() + i + 1), Row::Next);
                if r.clicked() {
                    act = Some(QueueAct::PlayNext(i));
                }
            }
            if total > SHOWN {
                let more = total - SHOWN;
                let s = if p { format!("e mais {more}") } else { format!("and {more} more") };
                ui.label(RichText::new(s).color(theme::text_faint()));
            }
        } else if user.is_empty() {
            ui.add_space(14.0);
            let hint = tr(p, "Nada depois desta. Clique com o botão direito numa música para pôr na fila.", "Nothing after this one. Right-click a song to queue it.");
            ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
        }
    });
    match act {
        Some(QueueAct::PlayUser(i)) => app.music.jump_user(i),
        Some(QueueAct::PlayNext(i)) => app.music.jump_upcoming(i),
        Some(QueueAct::Remove(i)) => {
            app.music.queue.user.remove(i);
            app.music.save();
        }
        Some(QueueAct::Move(a, b)) if a != b => {
            app.music.queue.move_user(a, b);
            app.music.save();
        }
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Current,
    User,
    Next,
}

/// Linha da fila. O segundo valor diz se clicaram no X.
fn queue_row(app: &mut App, ui: &mut Ui, id: i64, number: &str, kind: Row) -> (egui::Response, bool) {
    let p = pt(app);
    let sense = if kind == Row::User { Sense::click_and_drag() } else { Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), sense);
    let mut remove = false;
    let Some(t) = app.music.track(id).cloned() else { return (resp, false) };
    if !ui.is_rect_visible(rect) {
        return (resp, false);
    }
    let hot = resp.hovered() || resp.contains_pointer() || resp.has_focus();
    if kind == Row::Current {
        ui.painter().rect_filled(rect, CornerRadius::same(radius::SM), theme::accent_soft());
    } else if hot {
        ui.painter().rect_filled(rect, CornerRadius::same(radius::SM), theme::bg_card_hover());
    }
    let cy = rect.center().y;
    let num = pos2(rect.min.x + 16.0, cy);
    if kind == Row::Current {
        widgets::equalizer(ui, num, theme::accent_text(), app.music.is_playing());
    } else {
        ui.painter().text(num, Align2::CENTER_CENTER, number, FontId::proportional(12.0), theme::text_muted());
    }
    let art = Rect::from_center_size(pos2(rect.min.x + 52.0, cy), Vec2::splat(38.0));
    widgets::paint_cover(ui, &mut app.music.covers, art, radius::SM, &CoverRef::track(&t));
    let x = art.max.x + 10.0;
    let w = rect.max.x - x - if kind == Row::User { 34.0 } else { 8.0 };
    let fg = if kind == Row::Current { theme::accent_text() } else { theme::text() };
    let g = theme::elided(ui.painter(), &t.title, theme::bold_id(13.0), fg, w);
    ui.painter().galley(pos2(x, cy - 18.0), g, fg);
    let g = theme::elided(ui.painter(), widgets::artist_label(&t, p), FontId::proportional(12.0), theme::text_muted(), w);
    ui.painter().galley(pos2(x, cy + 1.0), g, theme::text_muted());
    if kind == Row::User && hot {
        let at = Rect::from_center_size(pos2(rect.max.x - 18.0, cy), Vec2::splat(28.0));
        let b = ui.interact(at, resp.id.with("tirar"), Sense::click());
        let c = if b.hovered() { theme::text() } else { theme::text_muted() };
        theme::paint_icon(ui.painter(), at.center(), ic::X, FontId::proportional(14.0), c);
        remove = b.on_hover_text(tr(p, "Tirar da fila", "Remove from queue")).clicked();
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t.title));
    track_context_menu(app, &resp, &t);
    (resp, remove)
}

// --------------------------------------------------------------------- letra

/// Última linha cujo tempo já chegou.
fn current_line(lines: &[LyricLine], pos_ms: u64) -> Option<usize> {
    lines.iter().rposition(|l| l.at_ms.is_some_and(|t| t <= pos_ms as i64))
}

/// O verso cantado agora, quando a letra tem tempos.
pub fn sung_line(app: &mut App) -> Option<String> {
    let lines = app.music.lyrics()?;
    let at = current_line(&lines, app.music.song_position_ms()?)?;
    Some(lines[at].text.trim().to_string()).filter(|s| !s.is_empty())
}

fn lyrics_view(app: &mut App, ui: &mut Ui, size: f32) {
    let p = pt(app);
    let Some(sheet) = app.music.sheet() else {
        ui.add(egui::Spinner::new().color(theme::accent_text()));
        return;
    };
    let lines = &sheet.lines;
    let track = app.music.queue.current.unwrap_or_default();
    if lines.is_empty() {
        return no_lyrics(app, ui, track);
    }
    let song = app.music.song_position_ms();
    let now = song.and_then(|ms| current_line(lines, ms));
    ui.horizontal(|ui| {
        if theme::icon_button(ui, ic::TRANSLATE, 17.0, !sheet.translation.is_empty(), tr(p, "Tradução…", "Translation…")).clicked() {
            crate::ui::lyrics_ui::open_translation(app);
        }
        if theme::icon_button(ui, ic::IMAGE_SQUARE, 17.0, false, tr(p, "Trecho como imagem…", "Excerpt as image…")).clicked() {
            crate::ui::lyrics_ui::open_card(app, now);
        }
        if sheet.from_net {
            let tip = tr(p, "Letra do LRCLIB. Clique se não for a desta música.", "Lyrics from LRCLIB. Click if they're not for this song.");
            if theme::icon_button(ui, ic::X_CIRCLE, 17.0, false, tip).clicked() {
                app.music.lib.drop_net_lyrics(track);
                app.player_ui.asked = Some(track);
                app.music.forget_lyrics();
            }
        }
    });
    let mut seek = None;
    egui::ScrollArea::vertical().id_salt(("letra", track)).auto_shrink(false).show(ui, |ui| {
        ui.add_space(8.0);
        for (i, l) in lines.iter().enumerate() {
            if l.text.trim().is_empty() {
                ui.add_space(size * 0.8);
                continue;
            }
            // O verso de agora em foco e o resto apagado. O tamanho é um só: mudar de
            // verso não empurra os outros.
            let id = ui.scope_id().with(("verso", track, i));
            let lit = ui.ctx().animate_bool_with_time(id, now.is_none_or(|n| n == i), fade_time(0.25));
            let color = palettes::mix(theme::text_faint(), theme::text(), lit);
            let font = theme::bold_id(size * 1.06);
            let label = egui::Label::new(RichText::new(&l.text).font(font).color(color)).wrap();
            let r = ui.add(if l.at_ms.is_some() && song.is_some() { label.sense(Sense::click()) } else { label });
            if let (true, Some(t)) = (r.clicked(), l.at_ms) {
                seek = Some(t.max(0) as u64);
            }
            if let Some(other) = sheet.translation.get(i).filter(|s| !s.is_empty()) {
                let color = if now == Some(i) { theme::accent_text() } else { theme::text_muted() };
                ui.add(egui::Label::new(RichText::new(other).size(size * 0.82).color(color)).wrap());
                ui.add_space(4.0);
            }
            if now == Some(i) && app.player_ui.lyric_line != Some((track, i)) {
                app.player_ui.lyric_line = Some((track, i));
                r.scroll_to_me(Some(Align::Center));
            }
        }
        ui.add_space(ui.clip_rect().height() * 0.4);
    });
    if let Some(ms) = seek {
        app.music.seek(ms);
    }
}

/// Sem letra: com a busca ligada, procura uma vez; desligada, oferece.
fn no_lyrics(app: &mut App, ui: &mut Ui, track: i64) {
    use crate::ui::care_ui::{self, Ask};
    let p = pt(app);
    if app.music.jobs.lyrics.now().is_some() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(theme::accent_text()));
            ui.label(RichText::new(tr(p, "Procurando a letra…", "Looking for lyrics…")).color(theme::text_muted()));
        });
        return;
    }
    if app.player_ui.asked != Some(track) {
        app.player_ui.asked = Some(track);
        // Perguntada há menos de um mês, a resposta seria a mesma.
        if app.config.online_lyrics && app.music.lib.without_lyrics().contains(&track) {
            return care_ui::start(app, ui.ctx(), Ask::Lyrics, &[track]);
        }
    }
    let hint = tr(
        p,
        "Esta música não tem letra. Busque na internet, transcreva-a no Converter ou coloque um arquivo .lrc com o mesmo nome na pasta dela.",
        "No lyrics for this song. Look online, transcribe it in Converter, or put a .lrc file with the same name in its folder.",
    );
    ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
    ui.add_space(6.0);
    let label = format!("{}  {}", ic::GLOBE, tr(p, "Buscar letra", "Find lyrics"));
    if ui.add(theme::ghost_button(&label)).clicked() {
        care_ui::ask(app, ui.ctx(), Ask::Lyrics, vec![track]);
    }
}

// --------------------------------------------------------------- tela cheia

/// Fundo com a capa borrada, coberto pela cor do tema para o texto continuar
/// legível sobre qualquer capa. Devolve se havia capa para pintar.
pub fn paint_backdrop(app: &mut App, ui: &Ui, rect: Rect, cover: f32) -> bool {
    let Some(art) = app.music.current().filter(|t| !t.missing).map(crate::music::art) else { return false };
    let Some(big) = app.music.covers.big(&art) else { return false };
    ui.painter().image(big.blur.id(), rect, cover_page::crop(rect.size()), Color32::WHITE);
    ui.painter().rect_filled(rect, CornerRadius::ZERO, theme::bg_app().gamma_multiply(cover));
    true
}

/// Fundo do tema, quando ele tem um: a imagem da pessoa ou o desenho do app.
/// Em alto contraste não entra: ali nada deve disputar com o texto. Devolve se
/// pintou uma imagem, para os painéis ficarem translúcidos.
pub fn paint_scene(app: &App, ui: &Ui, rect: Rect) -> bool {
    let Some(skin) = app.skin().filter(|_| !app.config.high_contrast) else { return false };
    let k = theme::colors();
    let image = skin.paint_user_background(ui.painter(), rect, &k);
    if !image {
        skin.paint_backdrop(ui.painter(), rect, &k);
    }
    skin.paint_overlay(ui.painter(), rect, &k);
    image
}

pub fn render_fullscreen(app: &mut App, root: &mut Ui) {
    let p = pt(app);
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(theme::bg_app())).show(root, |ui| {
        let full = ui.max_rect();
        paint_backdrop(app, ui, full, 0.74);
        paint_scene(app, ui, full);
        let Some(t) = app.music.current().cloned() else {
            app.player_ui.fullscreen = false;
            return;
        };

        use crate::ui::titlebar;
        titlebar::drag_zone(ui, Rect::from_min_size(full.min, vec2(full.width(), 54.0)));
        // Os botões da janela ficam no canto; os daqui param antes deles.
        let controls = if titlebar::is_fullscreen(ui.ctx()) { 0.0 } else { titlebar::CONTROLS_W };
        let mut top = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(full.min + vec2(20.0, 14.0), vec2(full.width() - 40.0 - controls, 40.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if theme::icon_button(&mut top, ic::CARET_DOWN, 20.0, false, tr(p, "Voltar (Esc)", "Back (Esc)")).clicked() {
            app.player_ui.fullscreen = false;
        }
        let from = app.music.queue.context_name.clone();
        top.label(RichText::new(from).font(theme::bold_id(13.0)).color(theme::text_muted()));
        top.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tip = tr(p, "Janela em tela cheia (F11)", "Fullscreen window (F11)");
            if theme::icon_button(ui, ic::CORNERS_OUT, 18.0, app.fullscreen, tip).clicked() {
                app.set_fullscreen(ui.ctx(), !app.fullscreen);
            }
            let vinyl = app.config.vinyl;
            if theme::icon_button(ui, ic::VINYL_RECORD, 19.0, vinyl, tr(p, "Capa em disco de vinil", "Vinyl record cover")).clicked() {
                app.config.vinyl = !vinyl;
                app.config.save();
            }
            ui.add_space(6.0);
            clip_switch(app, ui);
        });

        let body = Rect::from_min_max(full.min + vec2(40.0, 62.0), full.max - vec2(40.0, 24.0));
        // O clipe usa a largura toda.
        let showing = app.music.clip().is_some();
        let side_by_side = body.width() > 820.0 && !showing;
        let gap = 48.0;
        let left = if side_by_side {
            Rect::from_min_size(body.min, vec2((body.width() - gap) * 0.54, body.height()))
        } else {
            body
        };
        if side_by_side {
            let right = Rect::from_min_max(pos2(left.max.x + gap, body.min.y), body.max);
            let mut r = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Min)));
            panel_content(app, &mut r);
        }

        // Título, barra e botões têm altura fixa; a capa fica com o que sobrar.
        let controls = 210.0;
        let side = (left.height() - controls).min(left.width()).clamp(90.0, 560.0);
        let block = side + controls;
        let y = left.min.y + ((left.height() - block) / 2.0).max(0.0);
        let mut art = Rect::from_min_size(pos2(left.center().x - side / 2.0, y), Vec2::splat(side));
        // Capa nítida: sobe até o alto da janela e se desfaz no fundo, como nas páginas.
        let melts = !showing && dissolves(app, &t);
        if melts {
            let side = ((body.max.y - controls - full.min.y) / MELT).min(left.width() + 80.0).max(90.0);
            art = Rect::from_min_size(pos2(left.center().x - side / 2.0, full.min.y), Vec2::splat(side));
        }
        let (w, bottom) = if showing {
            let h = (left.height() - controls).max(90.0);
            let area = Rect::from_min_size(left.min, vec2(left.width(), h));
            clip_view(app, ui, area);
            (left.width().min(760.0), area.max.y)
        } else {
            app.player_ui.stop_clip_video();
            big_cover(app, ui, art, &t, melts);
            let on_cover = ui.interact(art, ui.scope_id().with("capa-grande"), Sense::click());
            track_context_menu(app, &on_cover, &t);
            let w = if melts { art.width() * 0.8 } else { side };
            let bottom = if melts { art.min.y + art.height() * MELT } else { art.max.y };
            (w.clamp(300.0_f32.min(left.width()), left.width()), bottom)
        };
        let below = Rect::from_min_size(pos2(left.center().x - w / 2.0, bottom + 22.0), vec2(w, controls - 22.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(below).layout(Layout::top_down(Align::Min)));
        c.horizontal(|ui| {
            const ICON: f32 = 22.0;
            ui.spacing_mut().item_spacing.x = theme::space::SM;
            let tw = w - 2.0 * (ICON + theme::ICON_PAD * 2.0 + theme::space::SM);
            ui.allocate_ui_with_layout(vec2(tw, 56.0), Layout::top_down(Align::Min), |ui| {
                ui.set_min_width(tw);
                ui.spacing_mut().item_spacing.y = 2.0;
                let name = egui::Label::new(theme::title(&t.title, 24.0)).truncate().sense(Sense::click());
                let name = ui.add(name).on_hover_text(&t.title);
                track_context_menu(app, &name, &t);
                let artist = widgets::artist_label(&t, p);
                let r = ui.add(
                    egui::Label::new(RichText::new(artist).size(16.0).color(theme::text_muted()))
                        .truncate()
                        .sense(Sense::click()),
                );
                track_context_menu(app, &r, &t);
                if r.clicked() {
                    open_artist_of(app, &t);
                }
            });
            edit_button(app, ui, ICON);
            like_button(app, ui, ICON);
        });
        c.add_space(4.0);
        seek_bar(app, &mut c, w);
        c.add_space(6.0);
        c.allocate_ui_with_layout(vec2(w, 58.0), Layout::left_to_right(Align::Center), |ui| {
            const PLAY: f32 = 56.0;
            let (small, skip) = transport_icons(PLAY);
            let used = PLAY + 2.0 * (small + skip) + 8.0 * theme::ICON_PAD + 4.0 * theme::space::SM;
            ui.spacing_mut().item_spacing.x = theme::space::SM;
            ui.add_space(((w - used) / 2.0).max(0.0));
            transport(app, ui, PLAY);
        });
    });
}

/// Música | Clipe. A lista é da direita para a esquerda, como o resto do topo.
fn clip_switch(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let on = app.music.clip().is_some();
    if on && theme::icon_button(ui, ic::FOLDER_OPEN, 18.0, false, tr(p, "Trocar ou tirar o clipe", "Change or remove the video")).clicked() {
        clip_finder::open(app);
    }
    let label = match clip_finder::progress(app) {
        Some(f) => format!("{} {:.0}%", tr(p, "Clipe", "Video"), f * 100.0),
        None => tr(p, "Clipe", "Video").to_string(),
    };
    let tip = tr(p, "Assistir ao clipe desta música", "Watch this song's video");
    if ui.add(theme::choice(label, on)).on_hover_text(tip).clicked() && !on {
        match app.music.known_clip().filter(|c| c.path.exists()).cloned() {
            Some(c) => app.music.show_clip(c),
            None => clip_finder::open(app),
        }
    }
    if ui.add(theme::choice(tr(p, "Música", "Song"), !on)).clicked() {
        app.music.hide_clip();
    }
}

/// O maior tamanho com a proporção de `size` que cabe em `area`.
fn fit_in(area: Rect, size: Vec2) -> Vec2 {
    size * (area.width() / size.x).min(area.height() / size.y)
}

/// O quadro do clipe para o ponto em que o som está, ou para onde a barra é arrastada.
fn clip_view(app: &mut App, ui: &Ui, area: Rect) {
    let Some(clip) = app.music.clip().cloned() else { return };
    let pos = app.music.position_ms();
    if app.player_ui.clip.as_ref().is_none_or(|s| s.video.path() != clip.path) {
        let Some(ffmpeg) = app.engine.as_ref().map(|e| e.ffmpeg_path().to_path_buf()) else { return };
        // Até o primeiro quadro, supõe-se 16:9.
        let shown = fit_in(area, vec2(16.0, 9.0)) * ui.ctx().pixels_per_point();
        app.player_ui.clip = Some(Screen { video: ClipVideo::new(ffmpeg, clip, pos, shown, ui.ctx()), texture: None });
    }
    let dragged = app.player_ui.seeking.map(|f| (f as f64 * app.music.duration_ms() as f64) as u64);
    let Some(screen) = app.player_ui.clip.as_mut() else { return };
    let image = match dragged {
        Some(to) => screen.video.scrub(to),
        None => {
            if let Some(t) = &screen.texture {
                let shown = fit_in(area, t.resolution_vec2()) * ui.ctx().pixels_per_point();
                screen.video.fit(shown, pos);
            }
            screen.video.advance(pos)
        }
    };
    if let Some(image) = image {
        match &mut screen.texture {
            Some(t) => t.set(image, egui::TextureOptions::LINEAR),
            None => screen.texture = Some(ui.ctx().load_texture("clipe", image, egui::TextureOptions::LINEAR)),
        }
    }
    match &screen.texture {
        Some(t) => {
            let size = fit_in(area, t.resolution_vec2());
            widgets::paint_texture(ui.painter(), Rect::from_center_size(area.center(), size), radius::MD, t.id(), Color32::WHITE);
        }
        None => {
            let r = Rect::from_center_size(area.center(), Vec2::splat(28.0));
            egui::Spinner::new().color(theme::accent_text()).paint_at(ui, r);
        }
    }
    if app.music.is_playing() {
        ui.ctx().request_repaint_after(screen.video.next_in(pos));
    }
}

/// Onde, na altura da capa que se desfaz, começa o texto.
const MELT: f32 = 0.92;

/// Duração de uma animação, ou nenhuma quando o sistema pede menos movimento.
fn fade_time(s: f32) -> f32 {
    if theme::motion() { s } else { 0.0 }
}

/// Se a capa pode ir de borda a borda: grande o bastante, sem vinil, sem cenário do
/// tema para cobrir e fora do alto contraste.
fn dissolves(app: &mut App, t: &crate::music::library::Track) -> bool {
    if app.config.vinyl || app.config.high_contrast || !app.config.cover_pages || app.skin().is_some() {
        return false;
    }
    let art = CoverRef::track(t).art;
    let big = art.and_then(|a| app.music.covers.big(&a));
    big.is_some_and(|b| b.art.resolution()[0] >= cover_page::SHARP)
}

fn big_cover(app: &mut App, ui: &mut Ui, rect: Rect, t: &crate::music::library::Track, melts: bool) {
    // Em pausa a capa recua; ao tocar, volta.
    let id = ui.scope_id().with("capa-recua");
    let on = ui.ctx().animate_bool_with_time(id, app.music.is_playing(), fade_time(0.25));
    let still = if app.config.vinyl { 1.0 } else { 0.93 };
    let rect = Rect::from_center_size(rect.center(), rect.size() * egui::lerp(still..=1.0, cover_page::smooth(0.0, 1.0, on)));
    let cover = CoverRef::track(t);
    let big = cover.art.as_ref().and_then(|a| app.music.covers.big(a));
    if app.config.vinyl {
        let (c, r) = (rect.center(), rect.width() / 2.0);
        let painter = ui.painter();
        painter.circle_filled(c, r, Color32::from_rgb(0x12, 0x11, 0x13));
        for i in 0..14 {
            let k = r * (0.97 - i as f32 * 0.025);
            painter.circle_stroke(c, k, Stroke::new(1.0_f32, Color32::from_white_alpha(if i % 3 == 0 { 20 } else { 9 })));
        }
        // 33⅓ rotações por minuto, no tempo da música: pausar para o disco.
        let turn = (app.music.position_ms() as f64 / 1800.0).fract() as f32 * std::f32::consts::TAU;
        let tex = match &big {
            Some(b) => b.art.id(),
            None => app.music.covers.gradient(ui.ctx(), cover.colors),
        };
        widgets::paint_disc(ui.painter(), c, r * 0.6, tex, turn);
        ui.painter().circle_filled(c, r * 0.035, Color32::from_rgb(0x12, 0x11, 0x13));
        if app.music.is_playing() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        return;
    }
    if let (true, Some(b)) = (melts, &big) {
        use cover_page::smooth;
        return cover_page::faded(ui.painter(), rect, b.art.id(), widgets::FULL_UV, |x, y| {
            // No alto fica o nome da lista, que precisa ser lido.
            smooth(0.0, 0.22, y) * smooth(0.0, 0.16, x) * (1.0 - smooth(0.84, 1.0, x)) * (1.0 - smooth(0.62, 0.98, y))
        });
    }
    let shadow = egui::epaint::Shadow { offset: [0, 14], blur: 46, spread: 0, color: Color32::from_black_alpha(110) };
    ui.painter().add(shadow.as_shape(rect, CornerRadius::same(radius::LG)));
    match big {
        Some(b) => widgets::paint_texture(ui.painter(), rect, radius::LG, b.art.id(), Color32::WHITE),
        None => widgets::paint_cover(ui, &mut app.music.covers, rect, radius::LG, &cover),
    }
}

/// Atalhos do player. Só valem quando ninguém está digitando.
pub fn shortcuts(app: &mut App, ctx: &egui::Context) {
    use egui::Key;
    if ctx.memory(|m| m.focused().is_some()) || app.music.current().is_none() {
        return;
    }
    let pressed = |k: Key, cmd: bool| ctx.input(|i| i.key_pressed(k) && i.modifiers.command == cmd && !i.modifiers.alt);
    if pressed(Key::Space, false) {
        app.music.toggle();
    }
    if pressed(Key::ArrowRight, true) {
        app.music.next();
    }
    if pressed(Key::ArrowLeft, true) {
        app.music.prev();
    }
    let v = app.music.volume();
    if pressed(Key::ArrowUp, true) {
        app.music.set_volume((v + 0.05).min(1.0));
    }
    if pressed(Key::ArrowDown, true) {
        app.music.set_volume((v - 0.05).max(0.0));
    }
    if pressed(Key::L, true) {
        if let Some(id) = app.music.queue.current {
            app.music.toggle_like(id);
        }
    }
}

/// As abas de música aceitam arquivos de áudio arrastados para a janela.
pub fn accepts_drop(tab: Tab) -> bool {
    matches!(tab, Tab::Home | Tab::Songs | Tab::Liked | Tab::Playlists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_line_follows_the_clock() {
        let l = |at: Option<i64>| LyricLine { at_ms: at, text: "x".into() };
        let lines = [l(Some(1000)), l(Some(5000)), l(Some(9000))];
        assert_eq!(current_line(&lines, 0), None);
        assert_eq!(current_line(&lines, 1000), Some(0));
        assert_eq!(current_line(&lines, 8999), Some(1));
        assert_eq!(current_line(&lines, 60_000), Some(2));
        assert_eq!(current_line(&[l(None), l(None)], 9_999), None);
    }
}
