//! A abertura: a marca, e o que está sendo preparado quando há algo a baixar.
//!
//! O símbolo é a barra de progresso: enche de baixo para cima, como um volume
//! subindo. Sem nada a baixar, ele só enche e o app aparece.

use egui::{Align2, Rect, RichText, Ui, pos2, vec2};

use crate::app::App;
use crate::download::engine::{Setup, format_size, setup};
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::tr;

const SYMBOL: f32 = 124.0;
const WORD: f32 = 26.0;
/// Tempo para o símbolo encher quando não há o que baixar.
const FILL: f32 = 0.45;

pub enum Act {
    Retry,
    OpenLog,
}

pub fn render(app: &mut App, root: &mut Ui, error: Option<&str>) -> Option<Act> {
    let pt = app.config.lang == Lang::Pt;
    let ctx = root.ctx().clone();
    if app.brand_texture.is_none() {
        app.brand_texture = crate::app::load_brand_texture(&ctx);
    }
    if app.wordmark_texture.is_none() {
        app.wordmark_texture = crate::app::load_wordmark_texture(&ctx);
    }
    let work = setup();
    let mut act = None;
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(theme::bg_app())).show(root, |ui| {
        crate::ui::titlebar::strip(ui, None);
        crate::ui::titlebar::chrome(ui.ctx(), pt);
        // Altura do bloco, para ele ficar no meio também na janela mínima.
        let block = SYMBOL + 22.0 + WORD + if error.is_some() { 216.0 } else { 86.0 };
        ui.add_space(((ui.available_height() - block) / 2.0).max(0.0));
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let goal = match (error, &work) {
                (Some(_), _) => 0.0,
                (None, Some(w)) => w.fraction(),
                (None, None) => 1.0,
            };
            let id = egui::Id::unique("abertura");
            // O primeiro quadro começa vazio; dali em diante a animação alcança o alvo.
            let first = ctx.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(id), true));
            let level = ctx.animate_value_with_time(id.with("nivel"), if first { 0.0 } else { goal }, FILL);
            symbol(ui, app, level);
            ui.add_space(22.0);
            if let Some(tex) = &app.wordmark_texture {
                let [w, h] = tex.resolution();
                let size = vec2(WORD * w as f32 / h.max(1) as f32, WORD);
                ui.add(egui::Image::from_texture((tex.id(), size)).tint(theme::text()).alt_text(brand!()));
            }
            ui.add_space(26.0);
            if let Some(e) = error {
                act = failed(ui, e, pt);
            } else if let Some(w) = &work {
                working(ui, w, pt);
            }
        });
    });
    act
}

/// O símbolo apagado, e por cima a parte acesa até `level` (0 a 1).
fn symbol(ui: &mut Ui, app: &App, level: f32) {
    let Some(tex) = &app.brand_texture else { return };
    let [w, h] = tex.resolution();
    let size = vec2(SYMBOL * w as f32 / h.max(1) as f32, SYMBOL);
    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let level = level.clamp(0.0, 1.0);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(tex.id(), r, uv, theme::accent_text().gamma_multiply(0.16));
    let lit = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * level), r.max);
    let uv = Rect::from_min_max(pos2(0.0, 1.0 - level), uv.max);
    ui.painter().image(tex.id(), lit, uv, theme::accent_text());
}

fn working(ui: &mut Ui, w: &Setup, pt: bool) {
    ui.label(RichText::new(tr(pt, "Preparando o primeiro uso", "Getting ready for first use")).font(theme::bold_id(16.0)).color(theme::text()));
    ui.add_space(6.0);
    let what = match w.name {
        "ffmpeg" => tr(pt, "Baixando o ffmpeg, que converte os arquivos", "Downloading ffmpeg, which converts files"),
        _ => tr(pt, "Baixando o yt-dlp, que busca vídeos e músicas", "Downloading yt-dlp, which fetches videos and songs"),
    };
    ui.label(RichText::new(what).size(13.5).color(theme::text_muted()));
    ui.add_space(6.0);
    // Lugar fixo: o tamanho só se sabe depois que o servidor responde.
    let (r, _) = ui.allocate_exact_size(vec2(240.0, 18.0), egui::Sense::hover());
    if w.total > 0 {
        let of = tr(pt, "de", "of");
        let text = format!("{} {of} {}", format_size(w.got as i64), format_size(w.total as i64));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), theme::text_muted());
    }
}

fn failed(ui: &mut Ui, error: &str, pt: bool) -> Option<Act> {
    let mut act = None;
    let title = tr(pt, "Não foi possível baixar o que falta", "Couldn't download what's missing");
    ui.label(RichText::new(title).font(theme::bold_id(16.0)).color(theme::text()));
    ui.add_space(6.0);
    let hint = tr(
        pt,
        "No primeiro uso, o app baixa o yt-dlp e o ffmpeg. Confira a internet e tente de novo.",
        "On first use, the app downloads yt-dlp and ffmpeg. Check your internet and try again.",
    );
    ui.scope(|ui| {
        ui.set_max_width(440.0);
        ui.add(egui::Label::new(RichText::new(hint).size(13.5).color(theme::text_muted())).wrap());
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(error).size(12.0).color(theme::text_muted())).truncate()).on_hover_text(error);
    });
    ui.add_space(18.0);
    if ui.add(theme::accent_button(tr(pt, "Tentar de novo", "Try again"))).clicked() {
        act = Some(Act::Retry);
    }
    ui.add_space(8.0);
    if ui.add(theme::ghost_button(tr(pt, "Abrir o log", "Open log"))).clicked() {
        act = Some(Act::OpenLog);
    }
    act
}
