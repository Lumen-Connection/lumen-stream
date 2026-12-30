//! Catálogo de paletas e a matemática de cor por trás delas.
//!
//! Uma paleta é só uma **semente** de seis cores. Tudo o mais (barra lateral,
//! hover, bordas, campos, texto fraco) é derivado em `Colors::from_seed`, com o
//! contraste corrigido ali mesmo. Assim um tema novo é uma linha na tabela, e um
//! tema criado pelo usuário passa pela mesma garantia de legibilidade que os
//! embutidos.

use egui::Color32;
use serde::{Deserialize, Serialize};

/// Contraste mínimo (WCAG 2) para texto corrido e para texto grande/ícones.
pub const AA: f32 = 4.5;
pub const AA_LARGE: f32 = 3.0;

/// As seis cores que definem um tema. É também o formato salvo na config e o
/// que sai no "copiar tema".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seed {
    #[serde(with = "hex")]
    pub bg: Color32,
    #[serde(with = "hex")]
    pub card: Color32,
    #[serde(with = "hex")]
    pub text: Color32,
    #[serde(with = "hex")]
    pub muted: Color32,
    #[serde(with = "hex")]
    pub accent: Color32,
    #[serde(with = "hex")]
    pub danger: Color32,
}

impl Seed {
    pub fn is_dark(&self) -> bool {
        luminance(self.bg) < 0.18
    }
}

/// Tema criado pelo usuário.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub seed: Seed,
}

pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    /// Nome em inglês (igual ao português nos temas da comunidade).
    pub name_en: &'static str,
    pub seed: Seed,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const fn p(
    id: &'static str,
    name: &'static str,
    name_en: &'static str,
    [bg, card, text, muted, accent, danger]: [u32; 6],
) -> Palette {
    Palette {
        id,
        name,
        name_en,
        seed: Seed {
            bg: c(bg),
            card: c(card),
            text: c(text),
            muted: c(muted),
            accent: c(accent),
            danger: c(danger),
        },
    }
}

pub const DEFAULT_DARK: &str = "lumen";
pub const DEFAULT_LIGHT: &str = "lumen-light";

/// Temas embutidos. Os da casa vêm primeiro (os seis do Lumen Music, nas duas
/// versões); depois as paletas conhecidas da comunidade.
#[rustfmt::skip]
pub const BUILT_IN: &[Palette] = &[
    // Cores na ordem: fundo, cartão, texto, texto suave, destaque, perigo.
    // ── Lumen, escuros ──────────────────────────────────────────────
    p("lumen", "Volumen", "Volumen", [0x0b0c0a, 0x161815, 0xf2f3ee, 0xa3a89c, 0x2fe6c8, 0xff5d5d]),
    p("lumen-amoled", "Preto absoluto", "Pure black", [0x000000, 0x0e0e10, 0xf5f5f7, 0xa1a1aa, 0x2fe6c8, 0xff5d5d]),
    // ── Com cenário (ver `skins`) ───────────────────────────────────
    p("blue-hour", "Persona 3 Reload", "Persona 3 Reload", [0x07132b, 0x0f2147, 0xeaf4ff, 0x93b4dd, 0x3fc8ff, 0xff6f7d]),
    p("yellow-fog", "Persona 4 Revival", "Persona 4 Revival", [0x17140a, 0x262111, 0xfff8dc, 0xc9bd88, 0xffd91a, 0xff6a4d]),
    p("red-heist", "Persona 5 Royal", "Persona 5 Royal", [0x100809, 0x1f0d10, 0xfff7f5, 0xd3a8a8, 0xe5132d, 0xffb020]),
    p("reactor", "Final Fantasy VII", "Final Fantasy VII", [0x0b0f14, 0x161d26, 0xe6fff0, 0x96b3a6, 0x6dff8a, 0xff6b5a]),
    p("night-city", "Cyberpunk 2077", "Cyberpunk 2077", [0x0b0a12, 0x171424, 0xf2f6ff, 0xa7a3c2, 0xfcee0a, 0xff5470]),
    p("sand-plague", "Pathologic 3", "Pathologic 3", [0x15110d, 0x241d17, 0xeee4d0, 0xb3a48c, 0xd8694a, 0xff8a7a]),
    p("warm", "Vinil Quente", "Warm Vinyl", [0x1a1712, 0x2a2620, 0xf0ece4, 0xb8b0a2, 0xe8a44a, 0xe07070]),
    p("ocean", "Oceano", "Ocean", [0x0d1520, 0x162338, 0xe4f0f8, 0xa0c0d8, 0x4aa8e8, 0xf07070]),
    p("forest", "Floresta", "Forest", [0x121a12, 0x1f281f, 0xe8f0e8, 0xa8c0a8, 0x6bcf7f, 0xe57373]),
    p("purple", "Roxo Noturno", "Night Purple", [0x15101a, 0x261c30, 0xf0e8f8, 0xc0a8d8, 0xc084fc, 0xf4718a]),
    p("gray", "Cinza Moderno", "Modern Gray", [0x141414, 0x242424, 0xf5f5f5, 0xbdbdbd, 0xe0e0e0, 0xf26a67]),
    p("sakura", "Sakura", "Sakura", [0x1a1216, 0x2a1d24, 0xfbeef3, 0xd0a9b9, 0xff8fb3, 0xff6b6b]),
    p("cerrado", "Cerrado", "Cerrado", [0x17130f, 0x271f18, 0xf6ead9, 0xc4ab8c, 0xd98a3d, 0xe5694f]),
    p("aurora", "Aurora", "Aurora", [0x0b1416, 0x142226, 0xe4f7f3, 0x93b9b3, 0x4fe0b5, 0xff7a85]),
    // ── Comunidade, escuros ─────────────────────────────────────────
    p("catppuccin-mocha", "Catppuccin Mocha", "Catppuccin Mocha", [0x1e1e2e, 0x313244, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0xf38ba8]),
    p("catppuccin-macchiato", "Catppuccin Macchiato", "Catppuccin Macchiato", [0x24273a, 0x363a4f, 0xcad3f5, 0xa5adcb, 0xf5a97f, 0xed8796]),
    p("catppuccin-frappe", "Catppuccin Frappé", "Catppuccin Frappé", [0x303446, 0x414559, 0xc6d0f5, 0xa5adce, 0x8caaee, 0xe78284]),
    p("dracula", "Dracula", "Dracula", [0x282a36, 0x343746, 0xf8f8f2, 0xa4adcb, 0xbd93f9, 0xff6e6e]),
    p("nord", "Nord", "Nord", [0x2e3440, 0x3b4252, 0xeceff4, 0xb4bfd1, 0x88c0d0, 0xd0848c]),
    p("gruvbox", "Gruvbox", "Gruvbox", [0x282828, 0x3c3836, 0xebdbb2, 0xbdae93, 0xfabd2f, 0xfb6a58]),
    p("tokyo-night", "Tokyo Night", "Tokyo Night", [0x1a1b26, 0x24283b, 0xc0caf5, 0x9aa5ce, 0x7aa2f7, 0xf7768e]),
    p("tokyo-storm", "Tokyo Storm", "Tokyo Storm", [0x24283b, 0x2f3549, 0xc0caf5, 0xa1abd1, 0xbb9af7, 0xf7768e]),
    p("rose-pine", "Rosé Pine", "Rosé Pine", [0x191724, 0x26233a, 0xe0def4, 0x908caa, 0xebbcba, 0xeb6f92]),
    p("rose-pine-moon", "Rosé Pine Moon", "Rosé Pine Moon", [0x232136, 0x393552, 0xe0def4, 0xa09cbc, 0xc4a7e7, 0xeb6f92]),
    p("everforest", "Everforest", "Everforest", [0x2d353b, 0x3d484d, 0xd3c6aa, 0xa7b0a0, 0xa7c080, 0xe67e80]),
    p("kanagawa", "Kanagawa", "Kanagawa", [0x1f1f28, 0x2a2a37, 0xdcd7ba, 0xa6a69c, 0x7e9cd8, 0xe46876]),
    p("solarized-dark", "Solarized", "Solarized", [0x002b36, 0x073642, 0xeee8d5, 0x93a1a1, 0x2aa198, 0xe8635f]),
    p("one-dark", "One Dark", "One Dark", [0x21252b, 0x2c313a, 0xd7dae0, 0x9da5b4, 0x61afef, 0xe06c75]),
    p("monokai", "Monokai", "Monokai", [0x272822, 0x35362e, 0xf8f8f2, 0xb5b3a1, 0xa6e22e, 0xff5c8d]),
    p("ayu-dark", "Ayu", "Ayu", [0x0d1017, 0x161b24, 0xdcdad3, 0x8b929d, 0xe6b450, 0xf07178]),
    p("ayu-mirage", "Ayu Mirage", "Ayu Mirage", [0x1f2430, 0x2a3040, 0xdedcd6, 0x9ca4b0, 0xffcc66, 0xf28779]),
    p("night-owl", "Night Owl", "Night Owl", [0x011627, 0x0d2a42, 0xd6deeb, 0x8fa7bb, 0x7fdbca, 0xff6b6b]),
    p("synthwave", "Synthwave", "Synthwave", [0x1f1a2e, 0x2f2746, 0xfdf4ff, 0xb9a6d9, 0xff7edb, 0xfe6a75]),
    p("github-dark", "GitHub", "GitHub", [0x0d1117, 0x161b22, 0xe6edf3, 0x8d96a0, 0x58a6ff, 0xf85149]),
    p("flexoki", "Flexoki", "Flexoki", [0x100f0f, 0x1c1b1a, 0xe6e4d9, 0x9f9d96, 0xda702c, 0xd14d41]),
    // ── Lumen, claros ───────────────────────────────────────────────
    p("lumen-light", "Volumen", "Volumen", [0xf2f3ee, 0xffffff, 0x0b0c0a, 0x4a4d44, 0x0a7f6d, 0xc62828]),
    p("warm-light", "Vinil Quente", "Warm Vinyl", [0xfaf6ef, 0xffffff, 0x1f1810, 0x5c4f3e, 0xb86e12, 0xb71c1c]),
    p("ocean-light", "Oceano", "Ocean", [0xeef5fb, 0xffffff, 0x0c1824, 0x35566c, 0x0277bd, 0xc62828]),
    p("forest-light", "Floresta", "Forest", [0xeef6ee, 0xffffff, 0x101a10, 0x3a5a3a, 0x2e7d32, 0xc62828]),
    p("purple-light", "Roxo", "Purple", [0xf6f0fa, 0xffffff, 0x16101f, 0x4a3a62, 0x7b2cbf, 0xc2185b]),
    p("gray-light", "Cinza Moderno", "Modern Gray", [0xf4f5f7, 0xffffff, 0x12141a, 0x3d4450, 0x2563eb, 0xc62828]),
    p("sakura-light", "Sakura", "Sakura", [0xfdf2f6, 0xffffff, 0x2a141d, 0x6d4555, 0xc93a6e, 0xb3261e]),
    // ── Comunidade, claros ──────────────────────────────────────────
    p("catppuccin-latte", "Catppuccin Latte", "Catppuccin Latte", [0xeff1f5, 0xffffff, 0x4c4f69, 0x5c5f77, 0x8839ef, 0xd20f39]),
    p("nord-light", "Nord", "Nord", [0xeceff4, 0xffffff, 0x2e3440, 0x4c566a, 0x4c6f99, 0xb23b47]),
    p("gruvbox-light", "Gruvbox", "Gruvbox", [0xfbf1c7, 0xfff9e0, 0x3c3836, 0x665c54, 0xaf3a03, 0x9d0006]),
    p("rose-pine-dawn", "Rosé Pine Dawn", "Rosé Pine Dawn", [0xfaf4ed, 0xfffaf3, 0x464261, 0x6a6783, 0xa8566b, 0xb4637a]),
    p("everforest-light", "Everforest", "Everforest", [0xfdf6e3, 0xfffbef, 0x4a565e, 0x67736d, 0x6b7d00, 0xc9413e]),
    p("solarized-light", "Solarized", "Solarized", [0xeee8d5, 0xfdf6e3, 0x073642, 0x586e75, 0x1a7f78, 0xc72b28]),
    p("one-light", "One Light", "One Light", [0xf3f3f4, 0xffffff, 0x383a42, 0x5c5f68, 0x4078f2, 0xc9362b]),
    p("ayu-light", "Ayu", "Ayu", [0xf4f5f6, 0xffffff, 0x45494f, 0x646a72, 0xb86a00, 0xd14343]),
    p("github-light", "GitHub", "GitHub", [0xf6f8fa, 0xffffff, 0x1f2328, 0x59636e, 0x0969da, 0xcf222e]),
    p("flexoki-light", "Flexoki", "Flexoki", [0xf2f0e5, 0xfffcf0, 0x100f0f, 0x575653, 0xbc5215, 0xaf3029]),
];

/// Cores prontas para o destaque. O seletor livre fica ao lado delas.
pub const ACCENTS: &[(&str, &str, Color32)] = &[
    ("Volumen", "Volumen", c(0x2fe6c8)),
    ("Laranja", "Orange", c(0xff5722)),
    ("Vermelho", "Red", c(0xef4444)),
    ("Coral", "Coral", c(0xfb7185)),
    ("Rosa", "Pink", c(0xec4899)),
    ("Fúcsia", "Fuchsia", c(0xd946ef)),
    ("Roxo", "Purple", c(0xa855f7)),
    ("Violeta", "Violet", c(0x8b5cf6)),
    ("Índigo", "Indigo", c(0x6366f1)),
    ("Azul", "Blue", c(0x3b82f6)),
    ("Céu", "Sky", c(0x0ea5e9)),
    ("Ciano", "Cyan", c(0x06b6d4)),
    ("Turquesa", "Teal", c(0x14b8a6)),
    ("Esmeralda", "Emerald", c(0x10b981)),
    ("Verde", "Green", c(0x22c55e)),
    ("Lima", "Lime", c(0x84cc16)),
    ("Amarelo", "Yellow", c(0xeab308)),
    ("Âmbar", "Amber", c(0xf59e0b)),
    ("Grafite", "Graphite", c(0x94a3b8)),
];

pub fn by_id(id: &str) -> Option<&'static Palette> {
    BUILT_IN.iter().find(|p| p.id == id)
}

/// Todas as cores que a interface usa, já resolvidas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub hover: Color32,
    pub input: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Destaque como preenchimento (botões, barras).
    pub accent: Color32,
    /// Destaque como texto/ícone: ajustado para ser lido sobre fundo e cartão.
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
}

impl Colors {
    pub fn from_seed(seed: &Seed, accent: Option<Color32>, high_contrast: bool) -> Self {
        let dark = seed.is_dark();
        // Em alto contraste o fundo vai ao extremo e o texto também; o destaque
        // do tema continua, que é o que dá identidade.
        let (bg, card, text) = match (high_contrast, dark) {
            (true, true) => (Color32::BLACK, c(0x0a0a0a), Color32::WHITE),
            (true, false) => (Color32::WHITE, Color32::WHITE, Color32::BLACK),
            (false, _) => (seed.bg, seed.card, seed.text),
        };
        let edge = if dark { Color32::BLACK } else { seed.text };
        let sidebar = mix(bg, edge, if dark { 0.28 } else { 0.045 });
        let hover = mix(card, text, if dark { 0.08 } else { 0.07 });
        let input = mix(bg, card, if dark { 0.65 } else { 1.0 });
        let border_strength = match (high_contrast, dark) {
            (true, _) => 0.75,
            (false, true) => 0.11,
            (false, false) => 0.15,
        };
        let border = mix(card, text, border_strength);
        let accent = accent.unwrap_or(seed.accent);
        let accent_soft = mix(card, accent, if dark { 0.20 } else { 0.14 });

        // O texto precisa ser lido no pior fundo em que aparece.
        let grounds = [bg, card, sidebar, hover];
        let text = readable(text, &grounds, if high_contrast { 12.0 } else { 7.0 });
        let muted_seed = if high_contrast { mix(text, bg, 0.12) } else { seed.muted };
        let muted = readable(muted_seed, &grounds, AA);
        let faint_min = if high_contrast { AA } else { AA_LARGE };
        let faint = readable(mix(muted, bg, 0.30), &grounds, faint_min);

        Colors {
            dark,
            bg,
            sidebar,
            card,
            hover,
            input,
            border,
            text,
            muted,
            faint,
            accent,
            accent_text: readable(accent, &[bg, card, sidebar, hover, accent_soft], AA),
            accent_soft,
            on_accent: on_color(accent),
            danger: readable(seed.danger, &grounds, AA),
        }
    }
}

impl Seed {
    /// O tema banhado na cor de uma capa: continua claro ou escuro, e o contraste
    /// segue garantido por `Colors::from_seed`.
    pub fn bathed(&self, cover: Color32) -> Seed {
        let (pole, deep, near, light) = if self.is_dark() {
            (Color32::BLACK, 0.28, 0.42, Color32::WHITE)
        } else {
            (Color32::WHITE, 0.16, 0.07, Color32::BLACK)
        };
        let bg = mix(self.bg, mix(pole, cover, deep), 0.88);
        Seed {
            bg,
            card: mix(self.card, mix(pole, cover, near), 0.88),
            muted: mix(self.text, bg, 0.32),
            accent: mix(cover, light, 0.35),
            ..*self
        }
    }
}

impl Colors {
    /// Entre duas paletas, para a troca de capa passar em vez de saltar.
    pub fn between(a: &Colors, b: &Colors, t: f32) -> Colors {
        let m = |x: Color32, y: Color32| mix(x, y, t);
        Colors {
            dark: b.dark,
            bg: m(a.bg, b.bg),
            sidebar: m(a.sidebar, b.sidebar),
            card: m(a.card, b.card),
            hover: m(a.hover, b.hover),
            input: m(a.input, b.input),
            border: m(a.border, b.border),
            text: m(a.text, b.text),
            muted: m(a.muted, b.muted),
            faint: m(a.faint, b.faint),
            accent: m(a.accent, b.accent),
            accent_text: m(a.accent_text, b.accent_text),
            accent_soft: m(a.accent_soft, b.accent_soft),
            on_accent: m(a.on_accent, b.on_accent),
            danger: m(a.danger, b.danger),
        }
    }
}

/// Mistura em sRGB: `t = 0` devolve `a`, `t = 1` devolve `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Luminância relativa da WCAG 2.
pub fn luminance(color: Color32) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(color.r()) + 0.7152 * lin(color.g()) + 0.0722 * lin(color.b())
}

/// Razão de contraste entre duas cores, de 1 a 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Cor do rótulo sobre um preenchimento: branco ou quase preto.
pub fn on_color(fill: Color32) -> Color32 {
    // Prefere branco enquanto ele passa de AA_LARGE: é o que se espera num botão
    // colorido, e o rótulo dos botões é em negrito.
    if contrast(Color32::WHITE, fill) >= AA_LARGE {
        Color32::WHITE
    } else {
        c(0x141414)
    }
}

/// Aproxima `color` do branco ou do preto, o mínimo necessário para atingir
/// `min` de contraste em todos os `grounds`. Mantém o matiz sempre que possível.
pub fn readable(color: Color32, grounds: &[Color32], min: f32) -> Color32 {
    let worst = |x: Color32| grounds.iter().map(|g| contrast(x, *g)).fold(f32::MAX, f32::min);
    if worst(color) >= min {
        return color;
    }
    let pole = if worst(Color32::WHITE) >= worst(Color32::BLACK) {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    (1..=50)
        .map(|i| mix(color, pole, i as f32 / 50.0))
        .find(|x| worst(*x) >= min)
        .unwrap_or(pole)
}

/// Cor viva predominante de uma imagem, para o destaque acompanhar a capa.
/// Agrupa os pixels por matiz, ponderando por saturação e brilho; capas em preto
/// e branco devolvem `None` e o destaque do tema permanece.
pub fn vibrant(pixels: &[Color32]) -> Option<Color32> {
    const BINS: usize = 24;
    let mut weight = [0.0f32; BINS];
    let mut sum = [[0.0f32; 3]; BINS];
    for px in pixels.iter().filter(|p| p.a() > 200) {
        let hsva = egui::ecolor::Hsva::from(*px);
        if hsva.s < 0.25 || hsva.v < 0.2 {
            continue;
        }
        let w = hsva.s * hsva.s * hsva.v;
        let bin = ((hsva.h * BINS as f32) as usize).min(BINS - 1);
        weight[bin] += w;
        for (acc, ch) in sum[bin].iter_mut().zip([px.r(), px.g(), px.b()]) {
            *acc += ch as f32 * w;
        }
    }
    if weight.iter().sum::<f32>() < pixels.len() as f32 * 0.015 {
        return None;
    }
    let best = (0..BINS).max_by(|a, b| weight[*a].total_cmp(&weight[*b]))?;
    let ch = |i: usize| (sum[best][i] / weight[best]).round().clamp(0.0, 255.0) as u8;
    let mut hsva = egui::ecolor::Hsva::from(Color32::from_rgb(ch(0), ch(1), ch(2)));
    hsva.s = hsva.s.clamp(0.5, 0.85);
    hsva.v = hsva.v.clamp(0.7, 0.95);
    Some(Color32::from(hsva))
}

pub fn to_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

pub fn from_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(c)
}

/// Serialização das cores como `"#rrggbb"`: legível na config e colável.
mod hex {
    use super::*;
    use serde::de::Error;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(color: &Color32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&to_hex(*color))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Color32, D::Error> {
        let s = String::deserialize(d)?;
        from_hex(&s).ok_or_else(|| D::Error::custom(format!("cor inválida: {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_defaults_exist() {
        let mut ids: Vec<_> = BUILT_IN.iter().map(|p| p.id).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert!(by_id(DEFAULT_DARK).is_some_and(|p| p.seed.is_dark()));
        assert!(by_id(DEFAULT_LIGHT).is_some_and(|p| !p.seed.is_dark()));
    }

    // Garantia central: qualquer tema, com qualquer destaque, continua legível.
    #[test]
    fn every_palette_is_readable_with_every_accent() {
        let accents = ACCENTS.iter().map(|a| Some(a.2)).chain([None]);
        for accent in accents {
            for p in BUILT_IN {
                for hc in [false, true] {
                    let k = Colors::from_seed(&p.seed, accent, hc);
                    for g in [k.bg, k.card, k.sidebar, k.hover] {
                        assert!(contrast(k.muted, g) >= AA, "{} suave", p.id);
                        assert!(contrast(k.faint, g) >= AA_LARGE, "{} fraco", p.id);
                        assert!(contrast(k.accent_text, g) >= AA, "{} destaque", p.id);
                        assert!(contrast(k.danger, g) >= AA, "{} perigo", p.id);
                        // 7:1 é a meta; em fundos médios (Frappé) ela não existe
                        // nem com branco puro, então o piso é AA.
                        assert!(contrast(k.text, g) >= AA, "{} texto", p.id);
                    }
                    assert!(contrast(k.on_accent, k.accent) >= AA_LARGE, "{} botão", p.id);
                    assert_eq!(k.dark, p.seed.is_dark());
                }
            }
        }
    }

    // A mesma garantia com o tema banhado em qualquer cor de capa.
    #[test]
    fn every_palette_is_readable_bathed_in_any_cover() {
        for p in BUILT_IN {
            for hue in 0..24 {
                for (s, v) in [(0.5, 0.7), (0.85, 0.7), (0.5, 0.95), (0.85, 0.95)] {
                    let cover = Color32::from(egui::ecolor::Hsva::new(hue as f32 / 24.0, s, v, 1.0));
                    let k = Colors::from_seed(&p.seed.bathed(cover), None, false);
                    assert_eq!(k.dark, p.seed.is_dark(), "{} {hue}", p.id);
                    for g in [k.bg, k.card, k.sidebar, k.hover] {
                        assert!(contrast(k.text, g) >= AA, "{} texto {hue}", p.id);
                        assert!(contrast(k.muted, g) >= AA, "{} suave {hue}", p.id);
                        assert!(contrast(k.accent_text, g) >= AA, "{} destaque {hue}", p.id);
                    }
                    assert!(contrast(k.on_accent, k.accent) >= AA_LARGE, "{} botão {hue}", p.id);
                }
            }
        }
    }

    #[test]
    fn a_hostile_custom_seed_still_reads() {
        // Texto da mesma cor do fundo: a derivação precisa consertar.
        let gray = c(0x777777);
        let seed =
            Seed { bg: gray, card: gray, text: gray, muted: gray, accent: gray, danger: gray };
        let k = Colors::from_seed(&seed, None, false);
        assert!(contrast(k.text, k.bg) >= 4.0);
    }

    #[test]
    fn hex_roundtrip_and_rejects_garbage() {
        assert_eq!(from_hex("#ff5722"), Some(c(0xff5722)));
        assert_eq!(from_hex(" FF5722 "), Some(c(0xff5722)));
        assert_eq!(to_hex(c(0x0a0b0c)), "#0a0b0c");
        for bad in ["", "#fff", "#gggggg", "+12345", "ção1"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn seed_json_roundtrip() {
        let seed = BUILT_IN[0].seed;
        let json = serde_json::to_string(&seed).unwrap();
        assert!(json.contains("\"#2fe6c8\""));
        assert_eq!(serde_json::from_str::<Seed>(&json).unwrap(), seed);
    }

    #[test]
    fn vibrant_finds_colour_and_ignores_grayscale() {
        let gray: Vec<_> = (0..200).map(|i| Color32::from_gray(i as u8)).collect();
        assert_eq!(vibrant(&gray), None);
        let mut mixed = gray;
        mixed.extend(std::iter::repeat_n(c(0x1040e0), 60));
        let v = vibrant(&mixed).expect("há azul na imagem");
        assert!(v.b() > v.r() && v.b() > v.g());
    }
}
