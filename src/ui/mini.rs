//! Mini player: janela pequena, sempre por cima, com a capa, os controles e a linha
//! da letra que está sendo cantada.

use egui::{Align2, CornerRadius, FontId, Rect, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::ui::i18n::Lang;
use crate::ui::library_tab::track_context_menu;
use crate::ui::theme;
use crate::ui::widgets::{self, CoverRef, tr};

const SIZE: Vec2 = vec2(380.0, 124.0);

pub fn toggle(app: &mut App) {
    app.mini = !app.mini && app.music.current().is_some();
}

/// Traz a janela principal para a frente, de onde ela estiver.
pub fn show_main(app: &mut App, ctx: &egui::Context) {
    app.tray = None;
    for c in [ViewportCommand::Visible(true), ViewportCommand::Minimized(false), ViewportCommand::Focus] {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, c);
    }
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    if !app.mini {
        return;
    }
    if app.music.current().is_none() {
        app.mini = false;
        return;
    }
    let mut window = egui::ViewportBuilder::default()
        .with_title(concat!(brand!(), " mini"))
        .with_decorations(false)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_inner_size(SIZE);
    // Lida só ao abrir: depois, quem manda no lugar é quem arrasta.
    let first = !std::mem::replace(&mut app.mini_open, true);
    if first {
        app.mini_at = app.config.mini_pos.filter(|(x, y)| on_screen(ctx, *x + SIZE.x / 2.0, *y + SIZE.y / 2.0));
    }
    if let Some((x, y)) = app.mini_at {
        window = window.with_position(pos2(x, y));
    }
    let mut close = false;
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("mini-player"), window, |ui, _| {
        let vctx = ui.ctx().clone();
        close = content(app, ui) | vctx.input(|i| i.viewport().close_requested());
        crate::ui::player_ui::shortcuts(app, &vctx);
        let at = vctx.input(|i| i.viewport().outer_rect.map(|r| (r.min.x, r.min.y)));
        if let Some(at) = at.filter(|at| Some(*at) != app.config.mini_pos) {
            app.config.mini_pos = Some(at);
            app.config_dirty = true;
        }
    });
    if close {
        app.mini = false;
    }
    if !app.mini {
        app.mini_open = false;
    }
}

/// O ponto cai em algum monitor ligado? Uma tela desconectada esconderia a janela.
fn on_screen(ctx: &egui::Context, x: f32, y: f32) -> bool {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Point {
            x: i32,
            y: i32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MonitorFromPoint(at: Point, flags: u32) -> isize;
        }
        let scale = ctx.pixels_per_point();
        // SAFETY: recebe dois números e devolve um identificador; 0 é "nenhum monitor".
        unsafe { MonitorFromPoint(Point { x: (x * scale) as i32, y: (y * scale) as i32 }, 0) != 0 }
    }
    #[cfg(not(windows))]
    {
        let _ = (ctx, x, y);
        true
    }
}

/// Desenha e diz se é para fechar.
pub fn content(app: &mut App, ui: &mut Ui) -> bool {
    let p = app.config.lang == Lang::Pt;
    let Some(t) = app.music.current().cloned() else { return true };
    let full = Rect::from_min_size(ui.max_rect().min, SIZE.min(ui.max_rect().size()));
    ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, theme::bg_sidebar());

    // O fundo inteiro arrasta a janela; os botões vêm por cima.
    let ground = ui.interact(full, ui.scope_id().with("mover"), Sense::click_and_drag());
    if ground.double_clicked() {
        show_main(app, ui.ctx());
    } else if ground.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    track_context_menu(app, &ground, &t);

    let art = Rect::from_min_size(full.min + vec2(10.0, 10.0), Vec2::splat(full.height() - 24.0));
    widgets::paint_cover(ui, &mut app.music.covers, art, theme::radius::SM, &CoverRef::track(&t));

    let x = art.max.x + 14.0;
    let right = full.max.x - 10.0;
    let mut close = false;
    let corner = Rect::from_min_max(pos2(right - 66.0, full.min.y + 4.0), pos2(right, full.min.y + 36.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(corner).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        close = theme::icon_button(ui, ic::X, 14.0, false, tr(p, "Fechar o mini player", "Close the mini player")).clicked();
        let tip = tr(p, concat!("Abrir o ", brand!()), concat!("Open ", brand!()));
        if theme::icon_button(ui, ic::ARROWS_OUT_SIMPLE, 14.0, false, tip).clicked() {
            show_main(app, ui.ctx());
        }
    });

    let line = |ui: &Ui, y: f32, s: &str, font: FontId, color, w: f32| {
        let g = theme::elided(ui.painter(), s, font, color, w);
        ui.painter().galley(pos2(x, full.min.y + y), g, color);
    };
    line(ui, 10.0, &t.title, theme::bold_id(14.0), theme::text(), corner.min.x - x - 6.0);
    line(ui, 30.0, widgets::artist_label(&t, p), FontId::proportional(12.0), theme::text_muted(), corner.min.x - x - 6.0);
    if let Some(s) = crate::ui::player_ui::sung_line(app) {
        line(ui, 49.0, &s, FontId::proportional(12.0), theme::accent_text(), right - x);
    }

    let row = Rect::from_min_max(pos2(x - 6.0, full.max.y - 54.0), pos2(right, full.max.y - 14.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if theme::icon_button(ui, ic::SKIP_BACK, 18.0, false, tr(p, "Anterior", "Previous")).clicked() {
            app.music.prev();
        }
        let playing = app.music.is_playing();
        let tip = if playing { tr(p, "Pausar", "Pause") } else { tr(p, "Tocar", "Play") };
        ui.add_enabled_ui(app.music.can_play(), |ui| {
            if widgets::play_button(ui, 34.0, playing, tip).clicked() {
                app.music.toggle();
            }
        });
        if theme::icon_button(ui, ic::SKIP_FORWARD, 18.0, false, tr(p, "Próxima", "Next")).clicked() {
            app.music.next();
        }
        let tip = if t.liked { tr(p, "Descurtir", "Unlike") } else { tr(p, "Curtir", "Like") };
        if theme::icon_button(ui, ic::HEART, 17.0, t.liked, tip).clicked() {
            app.music.toggle_like(t.id);
        }
        let time = format!("{} / {}", widgets::clock(app.music.position_ms()), widgets::clock(app.music.duration_ms()));
        let at = pos2(ui.max_rect().max.x, ui.max_rect().center().y);
        ui.painter().text(at, Align2::RIGHT_CENTER, time, FontId::proportional(12.0), theme::text_faint());
    });

    let bar = Rect::from_min_max(pos2(full.min.x, full.max.y - 4.0), full.max);
    ui.painter().rect_filled(bar, CornerRadius::ZERO, theme::bg_card_hover());
    let done = app.music.position_ms() as f32 / app.music.duration_ms().max(1) as f32;
    let filled = Rect::from_min_size(bar.min, vec2(bar.width() * done.clamp(0.0, 1.0), bar.height()));
    ui.painter().rect_filled(filled, CornerRadius::ZERO, theme::accent());
    close
}
