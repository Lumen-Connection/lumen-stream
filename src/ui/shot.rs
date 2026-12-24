//! Um cartão que vira imagem: aparece na frente de tudo até a foto da tela chegar.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::app::App;
use crate::ui::widgets::tr;

/// Tempo para as capas do cartão chegarem antes da foto.
const SETTLE: Duration = Duration::from_millis(400);

pub struct Shot {
    since: Instant,
    frames: u8,
    asked: bool,
    out: Arc<Mutex<Option<ColorImage>>>,
}

pub enum Took {
    Waiting,
    Cancelled,
    Failed,
    Image(ColorImage),
}

impl Shot {
    pub fn new() -> Self {
        Shot { since: Instant::now(), frames: 0, asked: false, out: Arc::default() }
    }

    /// Um quadro da exportação. `paint` desenha o cartão no retângulo dado, que tem a
    /// proporção de `size` no maior tamanho que a janela permite.
    pub fn frame(&mut self, ctx: &egui::Context, size: Vec2, paint: impl FnOnce(&mut Ui, Rect)) -> Took {
        if let Some(image) = self.out.lock().unwrap().take() {
            return Took::Image(image);
        }
        if self.since.elapsed() > Duration::from_secs(5) {
            return Took::Failed;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return Took::Cancelled;
        }
        // Uns quadros para as fontes e as capas do cartão chegarem, depois a foto.
        self.frames = self.frames.saturating_add(1);
        let ask = !self.asked && self.frames >= 2 && self.since.elapsed() >= SETTLE;
        self.asked |= ask;
        let screen = ctx.content_rect();
        let scale = ((screen.width() - 32.0) / size.x).min((screen.height() - 32.0) / size.y);
        // Alinhado aos pixels da tela: o recorte não pega uma fresta do fundo.
        let ppp = ctx.pixels_per_point();
        let snap = |p: egui::Pos2| pos2((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp);
        let free = Rect::from_center_size(screen.center(), size * scale);
        let card = Rect::from_min_max(snap(free.min), snap(free.max));
        egui::Area::new(egui::Id::unique("cartao-export"))
            .order(egui::Order::Tooltip)
            .fixed_pos(screen.min)
            // Sem esmaecer: a foto sairia com a tela de baixo aparecendo por trás.
            .fade_in(false)
            .show(ctx, |ui| {
                // Engole os cliques e cobre a tela: nada por cima do cartão.
                ui.allocate_rect(screen, Sense::click_and_drag());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(235));
                paint(ui, card);
            });
        if ask {
            let (wake, out) = (ctx.clone(), self.out.clone());
            ctx.request_screenshot(move |full: Arc<ColorImage>| {
                // A folga cobre o erro de conta: o recorte trunca para baixo.
                *out.lock().unwrap() = Some(full.region(&card.translate(vec2(0.01, 0.01)), Some(ppp)));
                wake.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        Took::Waiting
    }
}

pub fn write_png(image: &ColorImage, path: &std::path::Path) -> Result<(), String> {
    // A janela é opaca: o canal alfa da captura não interessa.
    let pixels: Vec<u8> = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
    image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, pixels)
        .ok_or_else(|| "imagem incompleta".to_string())?
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())
}

/// Pergunta onde e grava. Devolve o que aconteceu num aviso.
pub fn finish(app: &mut App, took: Took, name: &str, p: bool) {
    let image = match took {
        Took::Image(i) => i,
        Took::Failed => return app.toast(tr(p, "Não foi possível gerar a imagem.", "Couldn't create the image."), true),
        _ => return,
    };
    let picked = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(name).save_file();
    let Some(mut path) = picked else { return };
    path.set_extension("png");
    match write_png(&image, &path) {
        Ok(()) => app.toast(tr(p, "Imagem salva.", "Image saved."), false),
        Err(e) => {
            crate::applog::error(&format!("cartão: {e}"));
            app.toast(tr(p, "Não foi possível salvar a imagem.", "Couldn't save the image."), true);
        }
    }
}
