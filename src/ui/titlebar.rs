//! Moldura própria da janela: a do Windows não acompanha o tema.
//!
//! Sem a moldura do sistema, mover, redimensionar, minimizar, maximizar e fechar
//! passam a ser nossos. O encaixe nas bordas e a sombra continuam com o Windows,
//! porque o arraste é entregue a ele.

use egui::{
    Align2, Context, CornerRadius, CursorIcon, FontId, Id, Order, PointerButton, Pos2, Rect, ResizeDirection,
    Sense, Ui, Vec2, ViewportCommand, pos2, vec2,
};
use egui_phosphor::regular as ic;

use crate::ui::theme;
use crate::ui::widgets::tr;

pub const HEIGHT: f32 = 36.0;
const BUTTON_W: f32 = 46.0;
/// Espaço que os três botões ocupam no canto de cima, à direita.
pub const CONTROLS_W: f32 = BUTTON_W * 3.0;
/// Faixa, dentro da janela, que serve de borda para redimensionar.
const EDGE: f32 = 5.0;

pub fn is_fullscreen(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

fn is_maximized(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Faixa do topo. `title` só aparece nas janelas sem barra lateral, que já traz o nome.
pub fn strip(root: &mut Ui, title: Option<&str>) {
    if is_fullscreen(root.ctx()) {
        return;
    }
    egui::Panel::top("titlebar")
        .exact_size(HEIGHT)
        .show_separator_line(false)
        .frame(egui::Frame::NONE)
        .show(root, |ui| {
            let rect = ui.max_rect();
            drag_zone(ui, rect);
            if let Some(title) = title {
                let width = (rect.width() - CONTROLS_W - 28.0).max(0.0);
                let g = theme::elided(ui.painter(), title, theme::bold_id(13.0), theme::text_muted(), width);
                ui.painter().galley(pos2(rect.min.x + 16.0, rect.center().y - g.size().y / 2.0), g, theme::text_muted());
            }
        });
}

/// Área vazia que move a janela. Chame antes de pôr botões por cima: no egui, quem
/// é desenhado depois fica com o clique.
pub fn drag_zone(ui: &mut Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    if is_fullscreen(&ctx) {
        return;
    }
    let r = ui.interact(rect, ui.scope_id().with("mover_janela"), Sense::click_and_drag());
    if r.double_clicked_by(PointerButton::Primary) {
        toggle_maximized(&ctx);
    } else if r.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn toggle_maximized(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
}

/// Botões e bordas, por cima de tudo: a janela tem de poder ser fechada mesmo com
/// um diálogo aberto.
pub fn chrome(ctx: &Context, pt: bool) {
    if is_fullscreen(ctx) {
        return;
    }
    let screen = ctx.content_rect();
    let maximized = is_maximized(ctx);
    let at = pos2(screen.max.x - CONTROLS_W, screen.min.y);
    egui::Area::new(Id::unique("titlebar_controls")).order(Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.horizontal(|ui| {
            if control(ui, ic::MINUS, tr(pt, "Minimizar", "Minimize"), false) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            let (icon, tip) = if maximized {
                (ic::COPY_SIMPLE, tr(pt, "Restaurar", "Restore"))
            } else {
                (ic::SQUARE, tr(pt, "Maximizar", "Maximize"))
            };
            if control(ui, icon, tip, false) {
                toggle_maximized(ctx);
            }
            if control(ui, ic::X, tr(pt, "Fechar janela", "Close window"), true) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });
    });
    if !maximized {
        edges(ctx, screen);
    }
}

fn control(ui: &mut Ui, icon: &str, tip: &str, close: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(BUTTON_W, HEIGHT), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let (bg, color) = match (hot, close) {
        (false, _) => (None, theme::text_muted()),
        (true, false) => (Some(theme::bg_card_hover()), theme::text()),
        // O texto escolhe entre claro e escuro conforme o vermelho de cada tema.
        (true, true) => (Some(theme::danger()), crate::ui::palettes::on_color(theme::danger())),
    };
    if let Some(bg) = bg {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    resp.on_hover_text(tip).clicked()
}

/// Quatro faixas finas em vez de uma área do tamanho da janela, que engoliria os
/// cliques de tudo o que está embaixo.
fn edges(ctx: &Context, screen: Rect) {
    let Rect { min, max } = screen;
    let sides = [
        Rect::from_min_max(min, pos2(max.x, min.y + EDGE)),
        Rect::from_min_max(pos2(min.x, max.y - EDGE), max),
        Rect::from_min_max(min, pos2(min.x + EDGE, max.y)),
        Rect::from_min_max(pos2(max.x - EDGE, min.y), max),
    ];
    for (i, rect) in sides.into_iter().enumerate() {
        let area = egui::Area::new(Id::unique(("window_edge", i))).order(Order::Foreground).fixed_pos(rect.min);
        area.show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(rect.size(), Sense::drag());
            let Some(dir) = resp.hover_pos().and_then(|p| direction(screen, p)) else { return };
            ctx.set_cursor_icon(cursor(dir));
            // No aperto, não no arraste: o sistema precisa assumir com o botão ainda embaixo.
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
            }
        });
    }
}

/// Borda sob o ponteiro. Perto da ponta vale a diagonal, com folga maior: acertar um
/// canto de 5 px é difícil.
fn direction(screen: Rect, p: Pos2) -> Option<ResizeDirection> {
    use ResizeDirection as D;
    let near = |d: f32, m: f32| d <= m;
    let (w, e) = (p.x - screen.min.x, screen.max.x - p.x);
    let (n, s) = (p.y - screen.min.y, screen.max.y - p.y);
    if !(near(w, EDGE) || near(e, EDGE) || near(n, EDGE) || near(s, EDGE)) {
        return None;
    }
    let corner = EDGE * 3.0;
    Some(match (near(n, corner), near(s, corner), near(w, corner), near(e, corner)) {
        (true, _, true, _) => D::NorthWest,
        (true, _, _, true) => D::NorthEast,
        (_, true, true, _) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::North,
        (_, true, ..) => D::South,
        (_, _, true, _) => D::West,
        _ => D::East,
    })
}

fn cursor(dir: ResizeDirection) -> CursorIcon {
    use ResizeDirection as D;
    match dir {
        D::North | D::South => CursorIcon::ResizeVertical,
        D::East | D::West => CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners() {
        use ResizeDirection as D;
        let s = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        for (x, y, want) in [
            (500.0, 2.0, Some(D::North)),
            (500.0, 598.0, Some(D::South)),
            (1.0, 300.0, Some(D::West)),
            (999.0, 300.0, Some(D::East)),
            (12.0, 2.0, Some(D::NorthWest)),
            (2.0, 12.0, Some(D::NorthWest)),
            (990.0, 598.0, Some(D::SouthEast)),
            (12.0, 12.0, None),
            (500.0, 300.0, None),
        ] {
            assert_eq!(direction(s, pos2(x, y)), want, "{x},{y}");
        }
    }
}
