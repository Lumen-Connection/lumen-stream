//! Temas com cenário: além das cores, um viajante que leva a música até o fim da
//! linha, um rastro, um ponto de chegada e um desenho de fundo.
//!
//! O que vem no app é desenhado aqui, com formas próprias. Quem quiser troca o
//! viajante por uma imagem sua, em `<dados>/skins/<id do tema>.png`, e o fundo
//! em `<id do tema>-bg.png`; os arquivos ficam só no computador da pessoa. O cenário vale só para os temas embutidos
//! listados em `Skin::of`.

use std::f32::consts::TAU;
use std::path::PathBuf;

use egui::epaint::TextShape;
use egui::{Align2, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};

use crate::ui::palettes::{Colors, mix};

/// Folga de cada lado da linha para o viajante não cobrir os tempos.
pub const INSET: f32 = 30.0;
/// Tamanho do viajante no player.
pub const SCALE: f32 = 1.25;
/// Caixa onde a imagem da pessoa cabe no player: deitada, para armas compridas.
const ART_BOX: egui::Vec2 = vec2(70.0, 36.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    /// Relógio perto da meia-noite, sobre ondas.
    BlueHour,
    /// Televisão de tubo sobre chiado.
    YellowFog,
    /// Cartão de visita sobre faixas inclinadas.
    RedHeist,
    /// Espada no traço do Volumen sobre um feixe de energia.
    Reactor,
    /// Moto de neon diante de uma cidade à noite.
    NightCity,
    /// Máscara de bico na estepe.
    SandPlague,
}

/// As duas cores de neon que acompanham o amarelo da cidade.
const NEON_CYAN: Color32 = Color32::from_rgb(0x00, 0xe5, 0xff);
const NEON_RED: Color32 = Color32::from_rgb(0xff, 0x2a, 0x6d);

impl Skin {
    pub fn of(palette_id: &str) -> Option<Skin> {
        match palette_id {
            "blue-hour" => Some(Skin::BlueHour),
            "yellow-fog" => Some(Skin::YellowFog),
            "red-heist" => Some(Skin::RedHeist),
            "reactor" => Some(Skin::Reactor),
            "night-city" => Some(Skin::NightCity),
            "sand-plague" => Some(Skin::SandPlague),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Skin::BlueHour => "blue-hour",
            Skin::YellowFog => "yellow-fog",
            Skin::RedHeist => "red-heist",
            Skin::Reactor => "reactor",
            Skin::NightCity => "night-city",
            Skin::SandPlague => "sand-plague",
        }
    }

    /// Arquivo que a pessoa pode colocar para personalizar este tema.
    pub fn user_file(self, extension: &str) -> PathBuf {
        crate::paths::data_dir().join("skins").join(format!("{}.{extension}", self.id()))
    }

    /// A imagem da pessoa, se houver, e a silhueta branca dela (o contorno que a
    /// separa do fundo). Lida uma vez por execução.
    fn user_art(self, ctx: &egui::Context) -> Option<(TextureHandle, TextureHandle)> {
        let key = egui::Id::unique(("arte-do-tema", self.id()));
        if let Some(cached) = ctx.data(|d| d.get_temp::<Option<(TextureHandle, TextureHandle)>>(key)) {
            return cached;
        }
        let art = image::open(self.user_file("png")).ok().map(|img| {
            let img = img.thumbnail(192, 192).to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let white: Vec<u8> = img.pixels().flat_map(|p| [255, 255, 255, p.0[3]]).collect();
            // Aparece bem menor que o arquivo: sem mipmap o traço serrilha.
            let options = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            let load = |rgba: &[u8]| {
                ctx.load_texture(self.id(), egui::ColorImage::from_rgba_unmultiplied(size, rgba), options)
            };
            (load(img.as_raw()), load(&white))
        });
        ctx.data_mut(|d| d.insert_temp(key, art.clone()));
        art
    }

    /// Pinta a imagem de fundo da pessoa, cortada para cobrir `rect` e coberta
    /// pela cor do tema para o texto continuar legível. `false` sem imagem.
    pub fn paint_user_background(self, p: &Painter, rect: Rect, k: &Colors) -> bool {
        let ctx = p.ctx();
        let key = egui::Id::unique(("fundo-do-tema", self.id()));
        let cached = ctx.data(|d| d.get_temp::<Option<(TextureHandle, f32)>>(key));
        let loaded = cached.unwrap_or_else(|| {
            let file = self.user_file("png").with_file_name(format!("{}-bg.png", self.id()));
            let loaded = image::ImageReader::open(file)
                .and_then(|r| r.with_guessed_format())
                .ok()
                .and_then(|r| r.decode().ok())
                .map(|img| {
                    let img = img.thumbnail(1920, 1920).to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                    let name = format!("{}-bg", self.id());
                    (ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR), dim_for(&img))
                });
            ctx.data_mut(|d| d.insert_temp(key, loaded.clone()));
            loaded
        });
        let Some((texture, dim)) = loaded else { return false };
        let [w, h] = texture.resolution().map(|n| n as f32);
        let cover = (rect.width() / w).max(rect.height() / h);
        let part = vec2(rect.width() / (w * cover), rect.height() / (h * cover));
        let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
        p.image(texture.id(), rect, uv, Color32::WHITE);
        match self {
            // Pouca cobertura: o amarelo é o que se quer ver. Mais à esquerda, onde se lê.
            Skin::NightCity => side_fade(p, rect, k.bg.gamma_multiply(0.40), k.bg.gamma_multiply(0.10)),
            // A arte já é escura; coberta como as outras, o vermelho sumiria.
            Skin::SandPlague => {
                p.rect_filled(rect, CornerRadius::ZERO, k.bg.gamma_multiply(0.25));
            }
            _ => {
                p.rect_filled(rect, CornerRadius::ZERO, k.bg.gamma_multiply(dim));
            }
        }
        true
    }

    /// A parte já tocada da linha, de `from` até `to`.
    pub fn paint_trail(self, p: &Painter, from: f32, to: f32, y: f32, k: &Colors) {
        if to - from < 1.0 {
            return;
        }
        let bar = |h: f32, c: Color32| {
            p.rect_filled(Rect::from_min_max(pos2(from, y - h), pos2(to, y + h)), CornerRadius::same(2), c);
        };
        match self {
            Skin::BlueHour => {
                let steps = ((to - from) / 2.0).ceil() as usize;
                let wave = (0..=steps)
                    .map(|i| {
                        let x = (from + i as f32 * 2.0).min(to);
                        pos2(x, y + ((x - from) / 16.0 * TAU).sin() * 2.5)
                    })
                    .collect();
                p.add(Shape::line(wave, Stroke::new(2.0_f32, k.accent)));
            }
            Skin::YellowFog => {
                let mut x = from;
                while x < to {
                    let r = Rect::from_min_max(pos2(x, y - 2.5), pos2((x + 5.0).min(to), y + 2.5));
                    p.rect_filled(r, CornerRadius::ZERO, k.accent);
                    x += 7.0;
                }
            }
            Skin::RedHeist => {
                let mut x = from;
                while x < to {
                    let end = (x + 7.0).min(to);
                    let pts = vec![pos2(x + 3.0, y - 3.5), pos2(end + 3.0, y - 3.5), pos2(end, y + 3.5), pos2(x, y + 3.5)];
                    p.add(Shape::convex_polygon(pts, k.accent, Stroke::NONE));
                    x += 10.0;
                }
            }
            Skin::Reactor => {
                bar(5.0, k.accent.gamma_multiply(0.18));
                bar(2.5, k.accent);
                bar(0.75, mix(k.accent, Color32::WHITE, 0.7));
            }
            Skin::NightCity => {
                // Blocos cortados em diagonal, como as barras da interface do jogo.
                bar(0.5, NEON_RED.gamma_multiply(0.6));
                let mut x = from;
                while x < to {
                    let end = (x + 8.0).min(to);
                    let block = vec![pos2(x + 3.0, y - 4.0), pos2(end + 3.0, y - 4.0), pos2(end, y + 2.0), pos2(x, y + 2.0)];
                    p.add(Shape::convex_polygon(block, k.accent, Stroke::NONE));
                    let echo = Rect::from_min_max(pos2(x, y + 4.0), pos2((x + 5.0).min(to), y + 5.0));
                    p.rect_filled(echo, CornerRadius::ZERO, NEON_CYAN);
                    x += 11.0;
                }
                let head = Rect::from_min_max(pos2(to - 2.0, y - 7.0), pos2(to, y + 7.0));
                p.rect_filled(head, CornerRadius::ZERO, NEON_CYAN);
            }
            Skin::SandPlague => {
                // Pincelada de tinta, de espessura irregular, com as horas riscadas.
                let steps = ((to - from) / 3.0).ceil() as usize;
                for i in 0..steps {
                    let x = from + i as f32 * 3.0;
                    let half = 1.6 + (x * 0.21).sin().abs() * 1.6;
                    let stroke = Rect::from_min_max(pos2(x, y - half), pos2((x + 3.2).min(to), y + half * 0.8));
                    p.rect_filled(stroke, CornerRadius::same(1), k.accent);
                }
                let mut x = from + 14.0;
                while x < to {
                    p.line_segment([pos2(x + 1.5, y - 6.5), pos2(x - 1.5, y + 6.5)], Stroke::new(1.4_f32, k.text.gamma_multiply(0.75)));
                    x += 22.0;
                }
            }
        }
    }

    /// O fim da linha, onde o viajante chega.
    pub fn paint_goal(self, p: &Painter, at: Pos2, k: &Colors) {
        let line = Stroke::new(1.5_f32, k.muted);
        match self {
            Skin::BlueHour => {
                p.circle_stroke(at, 5.5, line);
            }
            Skin::YellowFog => {
                p.circle_filled(at, 2.0, k.muted);
                p.circle_stroke(at, 6.0, line);
            }
            Skin::RedHeist => {
                p.add(Shape::closed_line(diamond(at, 6.0, 6.0), line));
                p.circle_filled(at, 1.8, k.accent);
            }
            Skin::Reactor => {
                p.add(Shape::closed_line(ring(at, 7.0, 6), line));
                p.circle_filled(at, 2.0, k.accent);
            }
            Skin::NightCity => {
                for side in [-1.0, 1.0] {
                    let x = at.x + side * 6.0;
                    let corner = vec![pos2(x - side * 3.5, at.y - 6.0), pos2(x, at.y - 6.0), pos2(x, at.y + 6.0), pos2(x - side * 3.5, at.y + 6.0)];
                    p.add(Shape::line(corner, line));
                }
                p.circle_filled(at, 1.8, NEON_CYAN);
            }
            Skin::SandPlague => {
                p.circle_stroke(at, 7.0, line);
                p.line_segment([at, at + vec2(0.0, -5.5)], line);
                p.line_segment([at, at + vec2(3.5, 2.0)], Stroke::new(1.5_f32, k.accent));
            }
        }
    }

    /// O que anda na linha, centrado em `at`. `s` é a escala (1 = player).
    pub fn paint_traveler(self, p: &Painter, at: Pos2, s: f32, k: &Colors) {
        let v = |x: f32, y: f32| at + vec2(x, y) * s;
        let pen = |w: f32, c: Color32| Stroke::new(w * s, c);
        if let Some((art, outline)) = self.user_art(p.ctx()) {
            let [w, h] = art.resolution().map(|n| n as f32);
            let fit = (ART_BOX.x / w).min(ART_BOX.y / h) * s / SCALE;
            let area = Rect::from_center_size(at, vec2(w, h) * fit);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            for i in 0..8 {
                let off = egui::emath::Rot2::from_angle(i as f32 / 8.0 * TAU) * vec2(1.4 * s, 0.0);
                p.image(outline.id(), area.translate(off), uv, Color32::WHITE);
            }
            p.image(art.id(), area, uv, Color32::WHITE);
            return;
        }
        match self {
            Skin::BlueHour => {
                let blue = mix(k.accent, Color32::WHITE, 0.12);
                // `turn` é a fração de volta a partir das doze; `y` negativo aponta para fora.
                let polar = |turn: f32, x: f32, y: f32| at + egui::emath::Rot2::from_angle(turn * TAU) * vec2(x, y) * s;
                p.circle_filled(at, 14.0 * s, mix(k.bg, Color32::BLACK, 0.5));
                p.circle_stroke(at, 14.0 * s, pen(1.3, blue));
                p.circle_stroke(at, 9.6 * s, pen(0.9, blue));
                for (hour, numeral) in ROMAN.into_iter().enumerate() {
                    let turn = hour as f32 / 12.0;
                    // Mais compridas em 12, 3, 6 e 9.
                    let tip = if hour % 3 == 0 { -17.4 } else { -16.2 };
                    let spike = vec![polar(turn, -1.1, -14.3), polar(turn, 0.0, tip), polar(turn, 1.1, -14.3)];
                    p.add(Shape::convex_polygon(spike, blue, Stroke::NONE));
                    // Numerais no anel, com o pé virado para o centro.
                    let mut x = -numeral.chars().map(glyph_width).sum::<f32>() / 2.0;
                    for letter in numeral.chars() {
                        for [x0, y0, x1, y1] in glyph(letter) {
                            p.line_segment([polar(turn, x + x0, *y0), polar(turn, x + x1, *y1)], pen(0.55, blue));
                        }
                        x += glyph_width(letter);
                    }
                }
                // Ponteiro quase na meia-noite e o dos segundos no onze.
                let hand = [(-0.5, 0.0), (-1.5, -6.4), (0.0, -9.6), (1.5, -6.4), (0.5, 0.0)];
                let hand = hand.iter().map(|&(x, y)| polar(-7.0 / 360.0, x, y)).collect();
                p.add(Shape::convex_polygon(hand, blue, Stroke::NONE));
                let eleven = -1.0 / 12.0;
                p.line_segment([polar(eleven, 0.0, 3.0), polar(eleven, 0.0, -9.3)], pen(0.7, blue));
                p.circle_filled(at, 1.4 * s, blue);
            }
            Skin::YellowFog => {
                for x in [-7.0, 7.0] {
                    p.line_segment([v(0.0, -7.0), v(x, -13.0)], pen(1.5, k.text));
                }
                for x in [-8.0, 8.0] {
                    p.line_segment([v(x, 8.0), v(x, 11.0)], pen(2.0, k.accent));
                }
                let body = Rect::from_min_max(v(-13.0, -7.0), v(13.0, 9.0));
                p.rect_filled(body, CornerRadius::same(4), k.accent);
                let screen = Rect::from_min_max(v(-10.0, -4.5), v(5.0, 6.5));
                p.rect_filled(screen, CornerRadius::same(3), k.bg);
                p.line_segment([v(-8.0, -0.5), v(3.0, -0.5)], pen(1.0, k.muted));
                p.line_segment([v(-6.0, 3.0), v(1.0, 3.0)], pen(1.0, k.accent));
                for y in [-2.0, 3.0] {
                    p.circle_filled(v(9.0, y), 1.6 * s, k.bg);
                }
            }
            Skin::RedHeist => {
                for (y, len) in [(-5.0, 11.0), (0.0, 16.0), (5.0, 9.0)] {
                    p.line_segment([v(-13.0 - len, y + 2.0), v(-13.0, y)], pen(1.5, k.accent));
                }
                let white = Color32::from_rgb(0xff, 0xf7, 0xf5);
                let card = vec![v(-12.0, -6.0), v(10.0, -10.0), v(13.0, 6.0), v(-9.0, 10.0)];
                p.add(Shape::convex_polygon(card, white, pen(1.5, k.accent)));
                p.add(Shape::convex_polygon(diamond(v(0.5, 0.0), 4.5 * s, 6.0 * s), k.accent, Stroke::NONE));
            }
            Skin::Reactor => {
                // No traço do logo do Volumen: formas grossas e chapadas, o olho
                // quadrado da cobra e o cabo que termina num elo, como o corpo enrolado.
                let body = mix(k.accent, Color32::WHITE, 0.7);
                let edge = pen(1.4, k.bg);
                let grip = Rect::from_min_max(v(-15.0, -2.2), v(-7.0, 2.2));
                p.rect_filled(grip, CornerRadius::ZERO, body);
                let loop_ = Rect::from_min_max(v(-21.0, -3.6), v(-15.0, 3.6));
                p.rect_stroke(loop_, CornerRadius::same(3), pen(2.6, body), StrokeKind::Middle);
                let blade = vec![v(-5.0, -5.0), v(21.0, -5.0), v(28.0, 0.0), v(21.0, 5.0), v(-5.0, 5.0)];
                p.add(Shape::convex_polygon(blade, body, edge));
                let guard = Rect::from_min_max(v(-8.0, -10.0), v(-3.0, 10.0));
                p.rect(guard, CornerRadius::same(2), k.accent, edge, StrokeKind::Outside);
                let eye = Rect::from_min_max(v(1.0, -1.8), v(4.6, 1.8));
                p.rect_filled(eye, CornerRadius::ZERO, k.bg);
                p.line_segment([v(8.0, 0.0), v(19.0, 0.0)], pen(1.8, k.accent));
            }
            Skin::NightCity => {
                for (y, len) in [(-3.0, 9.0), (1.0, 14.0)] {
                    p.line_segment([v(-15.0 - len, y), v(-15.0, y)], pen(1.3, NEON_RED));
                }
                for x in [-10.0, 11.0] {
                    p.circle_filled(v(x, 5.0), 5.5 * s, k.bg);
                    p.circle_stroke(v(x, 5.0), 5.5 * s, pen(2.0, k.text));
                    p.circle_filled(v(x, 5.0), 1.5 * s, NEON_CYAN);
                }
                p.line_segment([v(11.0, 5.0), v(7.0, -4.0)], pen(1.8, k.text));
                let body = vec![v(-13.0, -2.0), v(3.0, -7.0), v(10.0, -5.0), v(13.0, 1.0), v(4.0, 3.0), v(-7.0, 3.0)];
                p.add(Shape::convex_polygon(body, k.accent, pen(1.2, k.bg)));
                p.line_segment([v(3.0, -5.0), v(10.0, -2.5)], pen(1.8, NEON_CYAN));
                p.line_segment([v(-9.0, 0.0), v(1.0, 0.0)], pen(1.0, k.bg));
            }
            Skin::SandPlague => {
                let leather = mix(k.bg, k.text, 0.3);
                let bone = mix(k.text, k.bg, 0.08);
                p.circle_filled(v(-4.0, 0.0), 9.0 * s, leather);
                let crown = Rect::from_min_max(v(-10.0, -14.0), v(2.0, -7.0));
                p.rect_filled(crown, CornerRadius::same(2), leather);
                p.line_segment([v(-16.0, -7.0), v(8.0, -7.0)], pen(2.6, leather));
                p.line_segment([v(-10.0, -8.8), v(2.0, -8.8)], pen(1.4, k.accent));
                let beak = vec![v(0.0, -4.5), v(8.0, -3.5), v(20.0, 7.5), v(0.0, 4.5)];
                p.add(Shape::convex_polygon(beak, bone, pen(1.0, k.bg)));
                p.line_segment([v(6.0, 0.0), v(14.0, 4.5)], pen(0.8, leather));
                p.circle_filled(v(-1.0, -2.0), 3.2 * s, k.bg);
                p.circle_stroke(v(-1.0, -2.0), 3.2 * s, pen(1.4, k.accent));
            }
        }
    }

    /// Moldura por cima do fundo, tanto do desenho quanto da imagem da pessoa.
    pub fn paint_overlay(self, p: &Painter, rect: Rect, k: &Colors) {
        let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
        let inner = rect.shrink(6.0);
        if self == Skin::SandPlague {
            plague_frame(&p, rect, k);
        }
        if self != Skin::NightCity {
            return;
        }
        // Varredura de tela.
        let mut y = rect.min.y;
        while y < rect.max.y {
            p.rect_filled(Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), 1.0)), CornerRadius::ZERO, Color32::from_black_alpha(34));
            y += 4.0;
        }
        for (corner, dx, dy) in [
            (inner.left_top(), 1.0, 1.0),
            (inner.right_top(), -1.0, 1.0),
            (inner.left_bottom(), 1.0, -1.0),
            (inner.right_bottom(), -1.0, -1.0),
        ] {
            let bracket = vec![corner + vec2(dx * 28.0, 0.0), corner, corner + vec2(0.0, dy * 28.0)];
            p.add(Shape::line(bracket, Stroke::new(2.0_f32, k.accent.gamma_multiply(0.8))));
        }
        // Régua no alto e código de barras embaixo.
        for n in 0..24 {
            let x = rect.center().x - 96.0 + n as f32 * 8.0;
            let tall = if n % 6 == 0 { 8.0 } else { 4.0 };
            p.line_segment([pos2(x, inner.min.y), pos2(x, inner.min.y + tall)], Stroke::new(1.0_f32, NEON_RED.gamma_multiply(0.7)));
        }
        let mut x = inner.min.x + 40.0;
        for wide in [3.0, 1.0, 1.0, 4.0, 2.0, 1.0, 3.0, 1.0, 2.0, 5.0, 1.0, 2.0] {
            let stripe = Rect::from_min_size(pos2(x, inner.max.y - 9.0), vec2(wide, 9.0));
            p.rect_filled(stripe, CornerRadius::ZERO, NEON_CYAN.gamma_multiply(0.55));
            x += wide + 2.0;
        }
    }

    /// Desenho discreto atrás do conteúdo.
    pub fn paint_backdrop(self, p: &Painter, rect: Rect, k: &Colors) {
        let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
        let tint = |a: f32| k.accent.gamma_multiply(a);
        let (w, h) = (rect.width(), rect.height());
        match self {
            Skin::BlueHour => {
                let moon = pos2(rect.max.x - w * 0.1, rect.min.y + h * 0.16);
                p.circle_stroke(moon, h * 0.24, Stroke::new(h * 0.035, tint(0.09)));
                p.circle_stroke(moon, h * 0.34, Stroke::new(2.0_f32, tint(0.14)));
                for n in 0..5 {
                    let base = rect.max.y - 24.0 - n as f32 * 26.0;
                    let steps = (w / 8.0).ceil() as usize;
                    let wave = (0..=steps)
                        .map(|i| {
                            let x = i as f32 * 8.0;
                            pos2(rect.min.x + x, base + (x / 180.0 * TAU + n as f32 * 1.3).sin() * 9.0)
                        })
                        .collect();
                    p.add(Shape::line(wave, Stroke::new(1.5_f32, tint(0.14 - n as f32 * 0.022))));
                }
            }
            Skin::YellowFog => {
                let mut y = rect.min.y;
                while y < rect.max.y {
                    p.rect_filled(Rect::from_min_size(pos2(rect.min.x, y), vec2(w, 1.5)), CornerRadius::ZERO, tint(0.045));
                    y += 6.0;
                }
                // Faixas de neblina.
                for (at, tall) in [(0.22, 0.09), (0.58, 0.14), (0.86, 0.07)] {
                    let band = Rect::from_min_size(pos2(rect.min.x, rect.min.y + h * at), vec2(w, h * tall));
                    p.rect_filled(band, CornerRadius::ZERO, tint(0.03));
                }
            }
            Skin::RedHeist => {
                let slant = h * 0.45;
                for (from_right, wide, alpha) in [(0.30, 0.09, 0.16), (0.18, 0.03, 0.26), (0.11, 0.07, 0.10)] {
                    let x = rect.max.x - w * from_right;
                    let pts = vec![
                        pos2(x, rect.min.y),
                        pos2(x + w * wide, rect.min.y),
                        pos2(x + w * wide - slant, rect.max.y),
                        pos2(x - slant, rect.max.y),
                    ];
                    p.add(Shape::convex_polygon(pts, tint(alpha), Stroke::NONE));
                }
                // Retícula que some para longe do canto.
                for row in 0..12 {
                    for col in 0..12 - row {
                        let at = pos2(rect.max.x - 14.0 - col as f32 * 18.0, rect.max.y - 14.0 - row as f32 * 18.0);
                        p.circle_filled(at, 4.5 * (1.0 - (row + col) as f32 / 13.0), tint(0.22));
                    }
                }
            }
            Skin::Reactor => {
                for (x, wide, tall, alpha) in [
                    (0.62, 0.006, 0.55, 0.14),
                    (0.68, 0.022, 0.80, 0.06),
                    (0.76, 0.004, 0.95, 0.18),
                    (0.83, 0.035, 0.65, 0.05),
                    (0.91, 0.010, 0.88, 0.10),
                    (0.96, 0.003, 0.45, 0.16),
                ] {
                    let left = rect.min.x + w * x;
                    beam(&p, left, left + w * wide, rect.max.y - h * tall, rect.max.y, tint(alpha));
                }
                let core = pos2(rect.max.x - w * 0.12, rect.max.y - h * 0.14);
                for (r, width, alpha) in [(0.11, 2.0, 0.22), (0.17, 10.0, 0.06), (0.23, 1.0, 0.16)] {
                    p.add(Shape::closed_line(ring(core, h * r, 6), Stroke::new(width, tint(alpha))));
                }
            }
            Skin::NightCity => {
                // Sol cortado em fatias atrás dos prédios.
                let sun = pos2(rect.max.x - w * 0.22, rect.max.y - h * 0.46);
                p.circle_filled(sun, h * 0.2, NEON_RED.gamma_multiply(0.10));
                for n in 0..5 {
                    let top = sun.y + h * 0.034 * n as f32;
                    let cut = Rect::from_min_size(pos2(sun.x - h * 0.2, top), vec2(h * 0.4, 2.0 + n as f32));
                    p.rect_filled(cut, CornerRadius::ZERO, k.bg);
                }
                for (i, (x, wide, tall)) in SKYLINE.into_iter().enumerate() {
                    let base = Rect::from_min_max(
                        pos2(rect.min.x + w * x, rect.max.y - h * tall),
                        pos2(rect.min.x + w * (x + wide), rect.max.y),
                    );
                    p.rect_filled(base, CornerRadius::ZERO, tint(0.05));
                    p.line_segment([base.left_top(), base.right_top()], Stroke::new(1.5_f32, tint(0.3)));
                    let color = if i % 2 == 0 { NEON_CYAN } else { NEON_RED };
                    let mut y = base.min.y + 10.0;
                    while y < base.max.y - 6.0 {
                        let window = Rect::from_min_size(pos2(base.center().x - 2.0, y), vec2(4.0, 2.0));
                        p.rect_filled(window, CornerRadius::ZERO, color.gamma_multiply(0.3));
                        y += 16.0;
                    }
                }
            }
            Skin::SandPlague => {
                let center = pos2(rect.max.x - w * 0.2, rect.min.y + h * 0.42);
                let r = h * 0.4;
                p.circle_filled(center, r, tint(0.10));
                p.circle_filled(center, r * 0.7, k.bg.gamma_multiply(0.75));
                p.circle_stroke(center, r, Stroke::new(3.0_f32, tint(0.35)));
                p.circle_stroke(center, r * 0.93, Stroke::new(1.0_f32, tint(0.3)));
                let polar = |turn: f32, x: f32, y: f32| {
                    center + egui::emath::Rot2::from_angle(turn * TAU) * vec2(x, y) * (r / 14.0)
                };
                for n in 0..60 {
                    let turn = n as f32 / 60.0;
                    let from = if n % 5 == 0 { -13.0 } else { -13.5 };
                    p.line_segment([polar(turn, 0.0, from), polar(turn, 0.0, -14.0)], Stroke::new(1.0_f32, tint(0.3)));
                }
                for (hour, numeral) in ROMAN.into_iter().enumerate() {
                    let turn = hour as f32 / 12.0;
                    let mut x = -numeral.chars().map(glyph_width).sum::<f32>() / 2.0;
                    for letter in numeral.chars() {
                        for [x0, y0, x1, y1] in glyph(letter) {
                            let ends = [polar(turn, x + x0, *y0 + 1.0), polar(turn, x + x1, *y1 + 1.0)];
                            p.line_segment(ends, Stroke::new(2.0_f32, tint(0.45)));
                        }
                        x += glyph_width(letter);
                    }
                }
                p.line_segment([center, polar(-0.09, 0.0, -9.0)], Stroke::new(3.0_f32, tint(0.3)));
                p.line_segment([center, polar(0.31, 0.0, -6.5)], Stroke::new(4.0_f32, tint(0.3)));
                // Capim da estepe, sempre igual: o desenho não pode tremer.
                for n in 0..(w / 9.0) as usize {
                    let root = pos2(rect.min.x + n as f32 * 9.0, rect.max.y);
                    let tall = 16.0 + (n as f32 * 2.3).sin().abs() * 26.0;
                    let lean = (n as f32 * 1.7).sin() * 9.0;
                    p.line_segment([root, root + vec2(lean, -tall)], Stroke::new(1.0_f32, tint(0.22)));
                }
            }
        }
    }
}

/// Título em recortes, cada letra no seu pedaço de papel torto. Devolve `false`,
/// sem desenhar, quando não cabe numa linha só.
pub fn cutout_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    const PAD: egui::Vec2 = vec2(3.0, 0.0);
    const GAP: f32 = 3.0;
    let white = Color32::WHITE;
    let ink = Color32::from_rgb(0x10, 0x08, 0x09);
    let letters: Vec<_> = text
        .chars()
        .enumerate()
        .map(|(i, c)| {
            if c == ' ' {
                return None;
            }
            // Papel e tinta: branco no preto, preto no branco, branco no vermelho.
            let (paper, type_color) = [(white, ink), (ink, white), (k.accent, white), (ink, white)][i % 4];
            let font = crate::ui::theme::bold_id(if i % 3 == 0 { size * 1.12 } else { size });
            Some((ui.painter().layout_no_wrap(c.to_string(), font, type_color), paper, type_color))
        })
        .collect();
    let widths: Vec<f32> = letters.iter().map(|l| l.as_ref().map_or(size * 0.35, |l| l.0.size().x + PAD.x * 2.0)).collect();
    let total = widths.iter().sum::<f32>() + GAP * widths.len() as f32;
    if total + 8.0 > ui.available_width() {
        return false;
    }
    let tallest = letters.iter().flatten().map(|l| l.0.size().y).fold(size, f32::max);
    let (rect, resp) = ui.allocate_exact_size(vec2(total + 8.0, tallest + 8.0), Sense::hover());
    let p = ui.painter();
    let mut x = rect.min.x + 4.0;
    for (i, (letter, width)) in letters.into_iter().zip(widths).enumerate() {
        if let Some((galley, paper, type_color)) = letter {
            let angle: f32 = [-0.08, 0.06, -0.03, 0.09, -0.05][i % 5];
            let center = pos2(x + width / 2.0, rect.center().y);
            let half = galley.size() / 2.0 + PAD;
            let turn = egui::emath::Rot2::from_angle(angle);
            let corners = [vec2(-half.x, -half.y), vec2(half.x, -half.y), vec2(half.x, half.y), vec2(-half.x, half.y)]
                .map(|c| center + turn * c);
            let edge = if paper == ink { white } else { ink };
            p.add(Shape::convex_polygon(corners.to_vec(), paper, Stroke::new(1.5_f32, edge)));
            let at = center - galley.size() / 2.0;
            p.add(TextShape::new(at, galley, type_color).with_angle_and_anchor(angle, Align2::CENTER_CENTER));
        }
        x += width + GAP;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Título em serifada, maiúsculas espaçadas, com sombra e um fio embaixo.
/// Devolve `false`, sem desenhar, quando não cabe numa linha só.
pub fn serif_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    let layout = |color: Color32| {
        let format = egui::TextFormat {
            font_id: crate::ui::theme::bold_id(size * 0.9),
            extra_letter_spacing: 3.0,
            color,
            ..Default::default()
        };
        egui::text::LayoutJob::single_section(text.to_uppercase(), format)
    };
    let galley = ui.painter().layout_job(layout(k.text));
    let shadow = ui.painter().layout_job(layout(Color32::BLACK));
    let box_size = galley.size() + vec2(2.0, 8.0);
    if box_size.x > ui.available_width() {
        return false;
    }
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::hover());
    let p = ui.painter();
    p.galley(rect.min + vec2(2.0, 2.0), shadow, Color32::BLACK);
    let under = rect.min.y + galley.size().y + 3.0;
    p.galley(rect.min, galley, k.text);
    beam_line(p, pos2(rect.min.x, under), rect.width() + 60.0, k.accent);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Título grande e inclinado, com sombra na cor de destaque e uma faixa em
/// bisel por baixo. A inclinação vem da fonte. Devolve `false`, sem desenhar,
/// quando não cabe numa linha só.
pub fn slant_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    let font = crate::ui::theme::bold_id(size * 1.15);
    let upper = text.to_uppercase();
    let front = ui.painter().layout_no_wrap(upper.clone(), font.clone(), Color32::WHITE);
    let back = ui.painter().layout_no_wrap(upper, font, k.accent);
    let box_size = front.size() + vec2(18.0, 6.0);
    if box_size.x > ui.available_width() {
        return false;
    }
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::hover());
    let p = ui.painter();
    let (left, right, low) = (rect.min.x, rect.max.x, rect.min.y + front.size().y);
    let band = vec![pos2(left + 8.0, low - 10.0), pos2(right, low - 10.0), pos2(right - 8.0, low + 2.0), pos2(left, low + 2.0)];
    p.add(Shape::convex_polygon(band, k.accent.gamma_multiply(0.45), Stroke::NONE));
    let at = rect.min + vec2(6.0, 0.0);
    p.galley(at + vec2(3.0, 2.0), back, k.accent);
    p.galley(at, front, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Título preto sobre uma faixa torta na cor de destaque, com uma segunda faixa
/// deslocada por trás. Devolve `false`, sem desenhar, quando não cabe.
pub fn banner_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    let font = crate::ui::theme::bold_id(size);
    let galley = ui.painter().layout_no_wrap(text.to_uppercase(), font, k.on_accent);
    let box_size = galley.size() + vec2(36.0, 14.0);
    if box_size.x > ui.available_width() {
        return false;
    }
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::hover());
    let p = ui.painter();
    let (l, r, t, b) = (rect.min.x, rect.max.x - 6.0, rect.min.y + 2.0, rect.max.y - 6.0);
    let banner = [pos2(l, t + 3.0), pos2(r, t), pos2(r - 9.0, b), pos2(l + 3.0, b - 2.0)];
    let behind = banner.map(|c| c + vec2(6.0, 5.0)).to_vec();
    p.add(Shape::convex_polygon(behind, k.text.gamma_multiply(0.85), Stroke::NONE));
    p.add(Shape::convex_polygon(banner.to_vec(), k.accent, Stroke::NONE));
    p.galley(pos2(l + 14.0, (t + b - galley.size().y) / 2.0), galley, k.on_accent);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Título em maiúsculas com as cores separadas, como num sinal com defeito.
/// Devolve `false`, sem desenhar, quando não cabe numa linha só.
pub fn glitch_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    let font = crate::ui::theme::bold_id(size);
    let upper = text.to_uppercase();
    let layout = |ui: &Ui, color: Color32| ui.painter().layout_no_wrap(upper.clone(), font.clone(), color);
    let front = layout(ui, k.text);
    let box_size = front.size() + vec2(34.0, 16.0);
    if box_size.x > ui.available_width() {
        return false;
    }
    let cyan = layout(ui, NEON_CYAN);
    let red = layout(ui, NEON_RED);
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::hover());
    let p = ui.painter();
    let at = rect.min + vec2(16.0, 0.0);
    let under = rect.min.y + front.size().y + 4.0;
    let wide = front.size().x;
    let end = at.x + wide;
    // Marcador vermelho na margem, etiqueta e cantoneira.
    p.rect_filled(Rect::from_min_max(rect.min + vec2(0.0, 3.0), pos2(rect.min.x + 5.0, under + 8.0)), CornerRadius::ZERO, NEON_RED);
    let tag = vec![pos2(end + 8.0, under), pos2(end + 18.0, under), pos2(end + 12.0, under + 7.0), pos2(end + 2.0, under + 7.0)];
    p.add(Shape::convex_polygon(tag, NEON_CYAN, Stroke::NONE));
    p.galley(at + vec2(-2.5, 0.0), cyan, NEON_CYAN);
    p.galley(at + vec2(2.5, 1.0), red, NEON_RED);
    p.galley(at, front, k.text);
    let bar = |x: f32, wide: f32, color: Color32| {
        p.rect_filled(Rect::from_min_size(pos2(x, under), vec2(wide, 3.0)), CornerRadius::ZERO, color);
    };
    bar(at.x, wide.min(120.0), k.accent);
    bar(at.x + wide.min(120.0) + 4.0, 8.0, k.accent);
    p.line_segment([pos2(at.x, under + 7.0), pos2(end, under + 7.0)], Stroke::new(1.0_f32, NEON_RED.gamma_multiply(0.7)));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Prédios do fundo: começo e largura em fração da largura, altura em fração da altura.
const SKYLINE: [(f32, f32, f32); 8] = [
    (0.52, 0.05, 0.22),
    (0.58, 0.07, 0.38),
    (0.66, 0.04, 0.29),
    (0.71, 0.06, 0.52),
    (0.78, 0.05, 0.33),
    (0.84, 0.07, 0.44),
    (0.92, 0.035, 0.60),
    (0.96, 0.04, 0.26),
];

/// Fio horizontal que começa cheio e some.
fn beam_line(p: &Painter, from: Pos2, length: f32, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(from, color);
    mesh.colored_vertex(from + vec2(length, 0.0), Color32::TRANSPARENT);
    mesh.colored_vertex(from + vec2(0.0, 2.0), color);
    mesh.colored_vertex(from + vec2(length, 2.0), Color32::TRANSPARENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(Shape::mesh(mesh));
}

/// Quanto a cor do tema cobre a imagem: uma clara precisa de muito para o texto
/// se ler; uma já escura, coberta igual, sumiria.
fn dim_for(img: &image::RgbaImage) -> f32 {
    let sum: u64 = img.pixels().map(|p| (p.0[0] as u64 * 3 + p.0[1] as u64 * 6 + p.0[2] as u64) / 10).sum();
    let mean = sum as f32 / (img.width() * img.height()).max(1) as f32 / 255.0;
    (0.2 + mean * 1.6).clamp(0.4, 0.76)
}

/// Bordas escurecidas, filete duplo, poeira e os doze dias marcados no pé.
fn plague_frame(p: &Painter, rect: Rect, k: &Colors) {
    let edge = Color32::from_black_alpha(190);
    let deep = (rect.height() * 0.2).min(rect.width() * 0.2);
    for (from, to, inward) in [
        (rect.left_top(), rect.right_top(), vec2(0.0, deep)),
        (rect.left_bottom(), rect.right_bottom(), vec2(0.0, -deep)),
        (rect.left_top(), rect.left_bottom(), vec2(deep, 0.0)),
        (rect.right_top(), rect.right_bottom(), vec2(-deep, 0.0)),
    ] {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(from, edge);
        mesh.colored_vertex(to, edge);
        mesh.colored_vertex(from + inward, Color32::TRANSPARENT);
        mesh.colored_vertex(to + inward, Color32::TRANSPARENT);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        p.add(Shape::mesh(mesh));
    }
    for (shrink, alpha) in [(5.0, 0.75), (9.0, 0.35)] {
        let line = Stroke::new(1.0_f32, k.accent.gamma_multiply(alpha));
        p.rect_stroke(rect.shrink(shrink), CornerRadius::ZERO, line, StrokeKind::Inside);
    }
    for day in 0..12 {
        let x = rect.center().x - 66.0 + day as f32 * 12.0;
        let base = rect.max.y - 10.0;
        let tick = Stroke::new(2.0_f32, k.text.gamma_multiply(0.45));
        p.line_segment([pos2(x, base), pos2(x + 2.0, base - 8.0)], tick);
    }
    for n in 0..50 {
        let at = pos2(
            rect.min.x + rect.width() * (n as f32 * 0.618).fract(),
            rect.min.y + rect.height() * (n as f32 * 0.414).fract(),
        );
        p.circle_filled(at, 0.8 + (n % 3) as f32 * 0.5, k.text.gamma_multiply(0.14));
    }
}

/// Título de cartaz antigo: mostrador ao lado, maiúsculas e uma pincelada vermelha.
/// Devolve `false`, sem desenhar, quando não cabe numa linha só.
pub fn clock_heading(ui: &mut Ui, text: &str, size: f32, k: &Colors) -> bool {
    let format = egui::TextFormat {
        font_id: crate::ui::theme::bold_id(size),
        extra_letter_spacing: 2.0,
        color: k.text,
        ..Default::default()
    };
    let galley = ui.painter().layout_job(egui::text::LayoutJob::single_section(text.to_uppercase(), format));
    let dial = size * 0.45;
    let gap = dial * 2.0 + 10.0;
    let box_size = galley.size() + vec2(gap + 4.0, 12.0);
    if box_size.x > ui.available_width() {
        return false;
    }
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::hover());
    let p = ui.painter();
    let (wide, tall) = (galley.size().x, galley.size().y);
    let center = pos2(rect.min.x + dial + 2.0, rect.min.y + tall / 2.0);
    let red = Stroke::new(2.5_f32, k.accent);
    p.circle_stroke(center, dial, red);
    p.line_segment([center, center + vec2(0.0, -dial * 0.75)], red);
    p.line_segment([center, center + vec2(dial * 1.15, dial * 1.15)], red);
    let at = pos2(rect.min.x + gap, rect.min.y);
    p.galley(at + vec2(2.0, 2.0), galley.clone(), Color32::BLACK);
    p.galley(at, galley, k.text);
    let under = rect.min.y + tall + 4.0;
    let brush = vec![pos2(at.x, under), pos2(at.x + wide * 0.96, under + 1.0), pos2(at.x + wide + 4.0, under + 3.0), pos2(at.x + 6.0, under + 5.0)];
    p.add(Shape::convex_polygon(brush, k.accent, Stroke::NONE));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    true
}

/// Põe um contorno escuro em todo texto claro já desenhado nos painéis. Feito
/// sobre as formas prontas, vale para qualquer aba sem mexer em nenhuma. Texto
/// escuro (o dos botões amarelos) fica como está.
pub fn outline_light_text(ctx: &egui::Context) {
    ctx.graphics_mut(|g| {
        let list = g.entry(egui::LayerId::background());
        for i in 0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |clipped| outline(&mut clipped.shape));
        }
    });
}

fn outline(shape: &mut Shape) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(outline),
        Shape::Text(text) => {
            let set = text.galley.job.sections.first().map(|s| s.format.color);
            let color = text.override_text_color.unwrap_or(match set {
                Some(c) if c != Color32::PLACEHOLDER => c,
                _ => text.fallback_color,
            });
            let [r, g, b, _] = color.to_array().map(u32::from);
            if r * 3 + g * 6 + b < 1100 {
                return;
            }
            let mut under = text.clone();
            under.override_text_color = Some(Color32::from_black_alpha(170));
            under.underline = Stroke::NONE;
            let mut layers: Vec<Shape> = (0..8)
                .map(|i| {
                    let mut copy = under.clone();
                    copy.pos += egui::emath::Rot2::from_angle(i as f32 / 8.0 * TAU) * vec2(1.3, 0.0);
                    Shape::Text(copy)
                })
                .collect();
            let mut front = text.clone();
            // O cinza dos textos de apoio some no amarelo mesmo contornado.
            if r.max(g).max(b) - r.min(g).min(b) < 60 {
                front.override_text_color = Some(mix(color, Color32::WHITE, 0.65));
            }
            layers.push(Shape::Text(front));
            *shape = Shape::Vec(layers);
        }
        _ => {}
    }
}

/// Cobertura que muda de `left` para `right`.
fn side_fade(p: &Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(Shape::mesh(mesh));
}

/// Feixe que nasce forte embaixo e some em cima.
fn beam(p: &Painter, left: f32, right: f32, top: f32, bottom: f32, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(pos2(left, top), Color32::TRANSPARENT);
    mesh.colored_vertex(pos2(right, top), Color32::TRANSPARENT);
    mesh.colored_vertex(pos2(left, bottom), color);
    mesh.colored_vertex(pos2(right, bottom), color);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(Shape::mesh(mesh));
}

fn diamond(c: Pos2, half_w: f32, half_h: f32) -> Vec<Pos2> {
    vec![c - vec2(0.0, half_h), c + vec2(half_w, 0.0), c + vec2(0.0, half_h), c - vec2(half_w, 0.0)]
}

fn ring(c: Pos2, r: f32, sides: usize) -> Vec<Pos2> {
    (0..sides).map(|i| c + vec2((i as f32 / sides as f32 * TAU).cos(), (i as f32 / sides as f32 * TAU).sin()) * r).collect()
}

const ROMAN: [&str; 12] = ["XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI"];

fn glyph_width(letter: char) -> f32 {
    if letter == 'I' { 1.0 } else { 1.8 }
}

/// Traços `[x0, y0, x1, y1]` de uma letra romana no anel do relógio.
fn glyph(letter: char) -> &'static [[f32; 4]] {
    match letter {
        'I' => &[[0.5, -12.9, 0.5, -10.5]],
        'V' => &[[0.2, -12.9, 0.9, -10.5], [0.9, -10.5, 1.6, -12.9]],
        _ => &[[0.2, -12.9, 1.6, -10.5], [1.6, -12.9, 0.2, -10.5]],
    }
}

/// Anel em volta do viajante quando a linha está com o foco do teclado.
pub fn paint_focus(p: &Painter, at: Pos2, k: &Colors) {
    let around = Rect::from_center_size(at, vec2(62.0, 34.0));
    p.rect_stroke(around, CornerRadius::same(8), Stroke::new(1.5_f32, k.text), StrokeKind::Outside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::palettes::{self, BUILT_IN};

    #[test]
    fn a_user_image_replaces_the_traveler_and_a_broken_one_does_not() {
        for (skin, bytes) in [(Skin::BlueHour, None), (Skin::Reactor, Some(&b"nao e imagem"[..]))] {
            let file = skin.user_file("png");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            match bytes {
                Some(b) => std::fs::write(&file, b).unwrap(),
                None => image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255])).save(&file).unwrap(),
            }
            let ctx = egui::Context::default();
            assert_eq!(skin.user_art(&ctx).is_some(), bytes.is_none());
            std::fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn dark_images_are_dimmed_less_than_bright_ones() {
        let flat = |v: u8| image::RgbaImage::from_pixel(4, 4, image::Rgba([v, v, v, 255]));
        assert_eq!(dim_for(&flat(10)), 0.4);
        assert_eq!(dim_for(&flat(240)), 0.76);
    }

    #[test]
    fn each_scene_belongs_to_one_built_in_theme_and_draws() {
        let skins: Vec<_> = BUILT_IN.iter().filter_map(|p| Skin::of(p.id).map(|s| (s, p.seed))).collect();
        assert_eq!(skins.len(), 6, "um id de cenário não bate com o catálogo");
        assert_eq!(Skin::of(palettes::DEFAULT_DARK), None);
        let ctx = egui::Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            for (skin, seed) in &skins {
                let k = Colors::from_seed(seed, None, false);
                let p = ui.painter();
                skin.paint_backdrop(p, Rect::from_min_size(Pos2::ZERO, vec2(700.0, 450.0)), &k);
                skin.paint_overlay(p, Rect::from_min_size(Pos2::ZERO, vec2(700.0, 450.0)), &k);
                skin.paint_trail(p, 0.0, 200.0, 20.0, &k);
                skin.paint_goal(p, pos2(300.0, 20.0), &k);
                skin.paint_traveler(p, pos2(200.0, 20.0), 1.0, &k);
            }
        });
        assert!(out.shapes.len() > 40);
        out.drop_without_applying_deltas();
    }
}
