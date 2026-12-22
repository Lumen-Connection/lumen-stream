//! Retrospectiva: o que foi ouvido num mês ou num ano, e um cartão para salvar
//! como imagem. Tudo sai do histórico local; nada é enviado.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, TimeZone};
use egui::{Align2, Color32, ColorImage, CornerRadius, FontId, Painter, Rect, RichText, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::music::history::{Period, Recap, TOP, Top};
use crate::music::library::now_ms;
use crate::ui::i18n::Lang;
use crate::ui::widgets::{self, tr};
use crate::ui::{palettes, theme};

/// O cartão é desenhado nestas medidas e escalado para caber onde for.
const CARD_W: f32 = 480.0;
const CARD_H: f32 = 640.0;
/// Largura a partir da qual cartão e listas ficam lado a lado.
const SIDE_BY_SIDE: f32 = 860.0;
/// De quanto em quanto tempo o histórico é relido com a tela aberta.
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct RecapUi {
    /// `None` acompanha o mês de agora.
    pub period: Option<Period>,
    cache: Option<(Period, Instant, Arc<Recap>)>,
    export: Option<Export>,
}

/// Exportação em andamento: o cartão fica na frente de tudo até a foto chegar.
struct Export {
    since: Instant,
    frames: u8,
    shot: Arc<Mutex<Option<ColorImage>>>,
}

#[cfg(test)]
impl RecapUi {
    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }
}

fn recap_of(app: &mut App, period: Period) -> Arc<Recap> {
    if let Some((p, at, r)) = &app.recap.cache {
        if *p == period && at.elapsed() < REFRESH {
            return r.clone();
        }
    }
    let (from, to) = period.bounds();
    let recap = Arc::new(crate::music::history::summarize(&app.music.lib.plays_between(from, to)));
    app.recap.cache = Some((period, Instant::now(), recap.clone()));
    recap
}

fn month_name(month: u32, pt: bool) -> &'static str {
    const PT: [&str; 12] = [
        "Janeiro", "Fevereiro", "Março", "Abril", "Maio", "Junho", "Julho", "Agosto", "Setembro",
        "Outubro", "Novembro", "Dezembro",
    ];
    const EN: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let i = (month.clamp(1, 12) - 1) as usize;
    if pt { PT[i] } else { EN[i] }
}

fn period_name(period: Period, pt: bool) -> String {
    match period {
        Period::Year { year } => year.to_string(),
        Period::Month { year, month } => format!("{} {year}", month_name(month, pt)),
    }
}

/// "48 min" ou "12 h 05 min".
fn listened(ms: i64) -> String {
    let min = ms.max(0) / 60_000;
    match min / 60 {
        0 => format!("{min} min"),
        h => format!("{h} h {:02} min", min % 60),
    }
}

fn totals(r: &Recap, pt: bool) -> String {
    let plays = match (pt, r.plays) {
        (true, 1) => "reprodução",
        (true, _) => "reproduções",
        (false, 1) => "play",
        (false, _) => "plays",
    };
    let songs = match (pt, r.songs) {
        (true, 1) => "música",
        (true, _) => "músicas",
        (false, 1) => "song",
        (false, _) => "songs",
    };
    format!("{} {plays} · {} {songs}", r.plays, r.songs)
}

fn nothing(r: &Recap) -> bool {
    r.plays == 0 && r.ms == 0
}

pub fn render(app: &mut App, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    theme::page_header(
        ui,
        tr(p, "Retrospectiva", "Recap"),
        tr(p, "O que você ouviu, guardado só neste computador.", "What you listened to, kept on this computer only."),
    );
    ui.add_space(12.0);
    let now = Period::month_of(now_ms());
    let period = app.recap.period.unwrap_or(now);
    controls(app, ui, period, now, p);
    ui.add_space(14.0);

    let recap = recap_of(app, period);
    if nothing(&recap) {
        widgets::empty_state(
            ui,
            ic::CHART_BAR,
            tr(p, "Nada ouvido neste período", "Nothing played in this period"),
            tr(p, "O que tocar no Volumen passa a contar aqui.", "What you play in Volumen starts counting here."),
        );
    } else if ui.available_width() >= SIDE_BY_SIDE {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| preview(app, ui, &recap, period, 420.0, p));
            ui.add_space(24.0);
            ui.vertical(|ui| lists(app, ui, &recap, p));
        });
    } else {
        let width = ui.available_width().min(420.0);
        preview(app, ui, &recap, period, width, p);
        ui.add_space(18.0);
        lists(app, ui, &recap, p);
    }
    since_note(app, ui, period, p);
    export(app, ctx, &recap, period, p);
}

/// Avisa quando o período começou antes de o histórico existir: sem isto, um
/// total pequeno pareceria errado.
fn since_note(app: &App, ui: &mut Ui, period: Period, p: bool) {
    let Some(first) = app.music.lib.first_play_at() else { return };
    let (from, to) = period.bounds();
    if first <= from || first >= to {
        return;
    }
    let Some(d) = Local.timestamp_millis_opt(first).earliest() else { return };
    let date = if p {
        format!("{:02}/{:02}/{}", d.day(), d.month(), d.year())
    } else {
        format!("{} {}, {}", month_name(d.month(), false), d.day(), d.year())
    };
    ui.add_space(12.0);
    let text = if p { format!("O histórico começa em {date}.") } else { format!("History starts on {date}.") };
    ui.label(RichText::new(text).color(theme::text_faint()).size(12.5));
}

fn controls(app: &mut App, ui: &mut Ui, period: Period, now: Period, p: bool) {
    let yearly = matches!(period, Period::Year { .. });
    ui.horizontal_wrapped(|ui| {
        if ui.add(theme::choice(tr(p, "Mês", "Month"), !yearly)).clicked() && yearly {
            // Do ano escolhido, o mês de agora; de um ano passado, dezembro.
            let month = match now {
                Period::Month { year, month } if year == period.year() => month,
                _ => 12,
            };
            app.recap.period = Some(Period::Month { year: period.year(), month });
        }
        if ui.add(theme::choice(tr(p, "Ano", "Year"), yearly)).clicked() && !yearly {
            app.recap.period = Some(Period::Year { year: period.year() });
        }
        ui.add_space(10.0);
        if theme::icon_button(ui, ic::CARET_LEFT, 18.0, false, tr(p, "Período anterior", "Previous period")).clicked() {
            app.recap.period = Some(period.step(-1));
        }
        ui.label(RichText::new(period_name(period, p)).font(theme::bold_id(15.0)));
        let last = if yearly { Period::Year { year: now.year() } } else { now };
        ui.add_enabled_ui(period.bounds().0 < last.bounds().0, |ui| {
            if theme::icon_button(ui, ic::CARET_RIGHT, 18.0, false, tr(p, "Próximo período", "Next period")).clicked() {
                app.recap.period = Some(period.step(1));
            }
        });
    });
}

fn preview(app: &mut App, ui: &mut Ui, recap: &Recap, period: Period, width: f32, p: bool) {
    let scale = width / CARD_W;
    let (rect, _) = ui.allocate_exact_size(vec2(CARD_W * scale, CARD_H * scale), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_card(ui.painter(), rect, recap, period, p, 18);
    }
    ui.add_space(10.0);
    let label = format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr(p, "Salvar como PNG", "Save as PNG"));
    if ui.add(theme::accent_button(&label)).clicked() {
        app.recap.export = Some(Export { since: Instant::now(), frames: 0, shot: Default::default() });
    }
}

/// Desenha o cartão inteiro dentro de `rect`, que tem a proporção dele.
fn paint_card(painter: &Painter, rect: Rect, r: &Recap, period: Period, p: bool, rounding: u8) {
    let s = rect.width() / CARD_W;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let ground = theme::bg_card();
    painter.rect_filled(rect, CornerRadius::same(rounding), ground);
    let band = Rect::from_min_max(rect.min, at(CARD_W, 180.0));
    let top = CornerRadius { nw: rounding, ne: rounding, ..CornerRadius::ZERO };
    painter.rect_filled(band, top, palettes::mix(ground, theme::accent(), 0.22));
    painter.rect_filled(Rect::from_min_max(at(0.0, 176.0), at(CARD_W, 180.0)), CornerRadius::ZERO, theme::accent());

    let line = |x: f32, y: f32, w: f32, text: &str, font: FontId, color: Color32| {
        let g = theme::elided(painter, text, font, color, w * s);
        painter.galley(at(x, y), g, color);
    };
    let bold = |size: f32| theme::bold_id(size * s);
    let plain = |size: f32| FontId::proportional(size * s);
    let (fg, soft) = (theme::text(), theme::text_muted());

    let kicker = format!("{} · {}", brand!(), tr(p, "Retrospectiva", "Recap"));
    line(32.0, 26.0, 416.0, &kicker, bold(14.0), soft);
    line(32.0, 46.0, 416.0, &period_name(period, p), bold(34.0), fg);
    line(32.0, 100.0, 416.0, &listened(r.ms), bold(30.0), fg);
    line(32.0, 142.0, 416.0, &totals(r, p), plain(14.0), soft);

    line(32.0, 200.0, 416.0, tr(p, "Músicas", "Songs"), bold(15.0), soft);
    for (i, t) in r.tracks.iter().take(5).enumerate() {
        let y = 228.0 + i as f32 * 40.0;
        line(32.0, y + 6.0, 24.0, &(i + 1).to_string(), bold(18.0), soft);
        line(64.0, y, 330.0, &t.name, bold(15.0), fg);
        line(64.0, y + 19.0, 330.0, &t.artist, plain(12.0), soft);
        painter.text(at(448.0, y + 17.0), Align2::RIGHT_CENTER, format!("{}×", t.plays), bold(14.0), fg);
    }

    let column = |x: f32, heading: &str, list: &[Top]| {
        line(x, 446.0, 196.0, heading, bold(15.0), soft);
        for (i, t) in list.iter().take(5).enumerate() {
            let y = 474.0 + i as f32 * 27.0;
            line(x, y, 16.0, &(i + 1).to_string(), bold(13.0), soft);
            line(x + 20.0, y, 176.0, &t.name, plain(14.0), fg);
        }
    };
    column(32.0, tr(p, "Artistas", "Artists"), &r.artists);
    column(252.0, tr(p, "Álbuns", "Albums"), &r.albums);
}

fn lists(app: &mut App, ui: &mut Ui, r: &Recap, p: bool) {
    let various = tr(p, "Vários artistas", "Various artists");
    let unknown = tr(p, "Artista desconhecido", "Unknown artist");
    let mut play = None;
    let mut section = |ui: &mut Ui, heading: &str, list: &[Top], sub: Option<&str>| {
        if list.is_empty() {
            return;
        }
        ui.label(theme::title(heading, 18.0));
        ui.add_space(2.0);
        for (i, t) in list.iter().enumerate().take(TOP) {
            let detail = sub.map(|empty| if t.artist.is_empty() { empty } else { &t.artist });
            if row(ui, i + 1, t, detail).clicked() {
                play = Some(t.track);
            }
        }
        ui.add_space(14.0);
    };
    section(ui, tr(p, "Músicas mais ouvidas", "Most played songs"), &r.tracks, Some(unknown));
    section(ui, tr(p, "Artistas", "Artists"), &r.artists, None);
    section(ui, tr(p, "Álbuns", "Albums"), &r.albums, Some(various));
    // Clicar toca a faixa (ou a última ouvida do artista ou álbum), se ainda existe.
    if let Some(id) = play.filter(|id| app.music.track(*id).is_some()) {
        let ids = app.music.tracks.iter().map(|t| t.id).collect();
        app.music.play(id, ids, tr(p, "Biblioteca", "Library"));
    }
}

fn row(ui: &mut Ui, rank: usize, t: &Top, sub: Option<&str>) -> egui::Response {
    let height = if sub.is_some() { 42.0 } else { 30.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(rect, CornerRadius::same(8), theme::bg_card_hover());
        }
        let painter = ui.painter().clone();
        let cy = rect.center().y;
        painter.text(pos2(rect.min.x + 16.0, cy), Align2::CENTER_CENTER, rank.to_string(), FontId::proportional(13.0), theme::text_muted());
        let count = format!("{}× · {}", t.plays, listened(t.ms));
        let used = painter
            .text(pos2(rect.max.x - 10.0, cy), Align2::RIGHT_CENTER, count, FontId::proportional(12.5), theme::text_muted())
            .width();
        let (x, w) = (rect.min.x + 36.0, rect.width() - used - 58.0);
        let y = if sub.is_some() { cy - 17.0 } else { cy - 9.0 };
        let g = theme::elided(&painter, &t.name, theme::bold_id(14.0), theme::text(), w);
        painter.galley(pos2(x, y), g, theme::text());
        if let Some(sub) = sub {
            let g = theme::elided(&painter, sub, FontId::proportional(12.0), theme::text_muted(), w);
            painter.galley(pos2(x, cy + 2.0), g, theme::text_muted());
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t.name));
    resp
}

/// Enquanto exporta: mostra o cartão no maior tamanho que a janela permite, pede
/// a foto da tela e, quando ela chega, recorta e grava.
fn export(app: &mut App, ctx: &egui::Context, recap: &Recap, period: Period, p: bool) {
    let Some(state) = app.recap.export.as_mut() else { return };
    let shot = state.shot.lock().unwrap().take();
    if let Some(image) = shot {
        app.recap.export = None;
        return save(app, &image, period, p);
    }
    let gave_up = state.since.elapsed() > Duration::from_secs(5);
    if gave_up || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.recap.export = None;
        if gave_up {
            app.toast(tr(p, "Não foi possível gerar a imagem.", "Couldn't create the image."), true);
        }
        return;
    }

    let screen = ctx.content_rect();
    let scale = ((screen.width() - 32.0) / CARD_W).min((screen.height() - 32.0) / CARD_H);
    // Alinhado aos pixels da tela: o recorte não pega uma fresta do fundo.
    let ppp = ctx.pixels_per_point();
    let snap = |p: egui::Pos2| pos2((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp);
    let free = Rect::from_center_size(screen.center(), vec2(CARD_W, CARD_H) * scale);
    let card = Rect::from_min_max(snap(free.min), snap(free.max));
    egui::Area::new(egui::Id::unique("retrospectiva-export"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        // Sem esmaecer: a foto sairia com a tela de baixo aparecendo por trás.
        .fade_in(false)
        .show(ctx, |ui| {
            // Engole os cliques e cobre a tela: nada por cima do cartão.
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(235));
            // Sem cantos redondos: o recorte é um retângulo.
            paint_card(ui.painter(), card, recap, period, p, 0);
        });

    // Um quadro para o cartão assentar (fontes novas neste tamanho), depois a foto.
    state.frames = state.frames.saturating_add(1);
    if state.frames == 2 {
        let (out, wake) = (state.shot.clone(), ctx.clone());
        ctx.request_screenshot(move |full: Arc<ColorImage>| {
            // A folga cobre o erro de conta: o recorte trunca para baixo.
            *out.lock().unwrap() = Some(full.region(&card.translate(vec2(0.01, 0.01)), Some(ppp)));
            wake.request_repaint();
        });
    }
    ctx.request_repaint_after(Duration::from_millis(100));
}

fn file_name(period: Period) -> String {
    let when = match period {
        Period::Year { year } => year.to_string(),
        Period::Month { year, month } => format!("{year}-{month:02}"),
    };
    format!("volumen-retrospectiva-{when}.png")
}

fn write_png(image: &ColorImage, path: &std::path::Path) -> Result<(), String> {
    // A janela é opaca: o canal alfa da captura não interessa.
    let pixels: Vec<u8> = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
    image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, pixels)
        .ok_or_else(|| "imagem incompleta".to_string())?
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())
}

fn save(app: &mut App, image: &ColorImage, period: Period, p: bool) {
    let picked = rfd::FileDialog::new()
        .add_filter("PNG", &["png"])
        .set_file_name(file_name(period))
        .save_file();
    let Some(mut path) = picked else { return };
    path.set_extension("png");
    match write_png(image, &path) {
        Ok(()) => app.toast(tr(p, "Imagem salva.", "Image saved."), false),
        Err(e) => {
            crate::applog::error(&format!("retrospectiva: {e}"));
            app.toast(tr(p, "Não foi possível salvar a imagem.", "Couldn't save the image."), true);
        }
    }
}

/// Faixa do Início que leva à retrospectiva, quando já há o que mostrar.
pub fn home_banner(app: &mut App, ui: &mut Ui, p: bool) {
    if app.music.lib.first_play_at().is_none() {
        return;
    }
    // No começo do mês ainda não há nada: mostra o que passou.
    let now = Period::month_of(now_ms());
    let mut period = now;
    let mut recap = recap_of(app, period);
    if nothing(&recap) {
        period = now.step(-1);
        let (from, to) = period.bounds();
        recap = Arc::new(crate::music::history::summarize(&app.music.lib.plays_between(from, to)));
    }
    if nothing(&recap) {
        return;
    }
    let month = match period {
        Period::Month { month, .. } => month_name(month, p),
        Period::Year { .. } => "",
    };
    let heading = if p {
        format!("{}  Sua retrospectiva de {}", ic::CHART_BAR, month.to_lowercase())
    } else {
        format!("{}  Your {month} recap", ic::CHART_BAR)
    };
    ui.add_space(14.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_max_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            // A linha nasce da altura do botão, para o texto ficar centrado com ele.
            ui.set_row_height(ui.spacing().interact_size.y.max(34.0));
            ui.label(RichText::new(heading).font(theme::bold_id(15.0)));
            ui.label(RichText::new(format!("{} · {}", listened(recap.ms), totals(&recap, p))).color(theme::text_muted()));
            if ui.add(theme::ghost_button(tr(p, "Abrir", "Open"))).clicked() {
                app.go(Tab::Recap);
                app.recap.period = (period != now).then_some(period);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_file_names() {
        assert_eq!(listened(0), "0 min");
        assert_eq!(listened(59 * 60_000), "59 min");
        assert_eq!(listened(725 * 60_000), "12 h 05 min");
        assert_eq!(file_name(Period::Year { year: 2027 }), "volumen-retrospectiva-2027.png");
        assert_eq!(file_name(Period::Month { year: 2027, month: 3 }), "volumen-retrospectiva-2027-03.png");
    }

    #[test]
    fn the_crop_is_written_as_a_png_of_the_same_size() {
        let full = ColorImage::filled([200, 100], Color32::from_rgb(10, 20, 30));
        let cut = full.region(&Rect::from_min_size(pos2(10.0, 5.0), vec2(60.0, 40.0)), Some(1.5));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cartão.png");
        write_png(&cut, &path).unwrap();
        let read = image::open(&path).unwrap().to_rgba8();
        assert_eq!(read.dimensions(), (90, 60));
        assert_eq!(read.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }
}
