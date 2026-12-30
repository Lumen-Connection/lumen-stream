//! Aparência: galeria de temas, cor de destaque e editor de temas próprios.

use egui::{Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::config::settings::Theme;
use crate::ui::i18n::Lang;
use crate::ui::palettes::{self, Colors, CustomTheme, Seed};
use crate::ui::skins::Skin;
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

/// Filtro da galeria e editor aberto. Nada disso precisa ser salvo.
#[derive(Default)]
pub struct AppearanceUi {
    show_all: bool,
    kind: Kind,
    pub editing: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    All,
    Dark,
    Light,
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

fn commit(app: &mut App) {
    app.restyle = true;
    app.save_soon();
}

/// Passa a usar o tema `id`. Escolher um tema claro com o app no escuro (ou o
/// contrário) também troca o modo: quem clica num tema espera vê-lo.
fn select(app: &mut App, id: &str) {
    let Some(seed) = app.config.theme_seed(id) else { return };
    let dark = seed.is_dark();
    if dark {
        app.config.palette_dark = id.to_string();
    } else {
        app.config.palette_light = id.to_string();
    }
    if app.config.is_dark(app.system_is_dark()) != dark {
        app.config.theme = if dark { Theme::Dark } else { Theme::Light };
    }
    commit(app);
}

pub fn render(app: &mut App, ui: &mut Ui) {
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        mode_row(app, ui);
        ui.add_space(12.0);
        gallery(app, ui);
    });
    ui.add_space(16.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        accent_row(app, ui);
    });
}

fn mode_row(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    theme::section_label(ui, tr(p, "Modo", "Mode"));
    ui.horizontal_wrapped(|ui| {
        for (m, icon, label) in [
            (Theme::Dark, ic::MOON, tr(p, "Escuro", "Dark")),
            (Theme::Light, ic::SUN, tr(p, "Claro", "Light")),
            (Theme::System, ic::MONITOR, tr(p, "Igual ao sistema", "Match system")),
        ] {
            let on = app.config.theme == m;
            if ui.add(theme::choice(format!("{icon}  {label}"), on)).clicked() && !on {
                app.config.theme = m;
                commit(app);
            }
        }
    });
}

fn gallery(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let active = app.config.active_palette(app.system_is_dark()).to_string();
    let mut items: Vec<(String, String, Seed, bool)> = app
        .config
        .custom_themes
        .iter()
        .map(|t| (t.id.clone(), t.name.clone(), t.seed, true))
        .chain(palettes::BUILT_IN.iter().map(|x| {
            (x.id.to_string(), if p { x.name } else { x.name_en }.to_string(), x.seed, false)
        }))
        .collect();
    let total = items.len();
    items.retain(|i| match app.appearance.kind {
        Kind::All => true,
        Kind::Dark => i.2.is_dark(),
        Kind::Light => !i.2.is_dark(),
    });

    ui.horizontal_wrapped(|ui| {
        crate::ui::widgets::row_label(ui, RichText::new(tr(p, "Tema", "Theme")).font(theme::bold_id(12.0)).color(theme::text_muted()));
        ui.add_space(8.0);
        for (k, label) in [
            (Kind::All, tr(p, "Todos", "All")),
            (Kind::Dark, tr(p, "Escuros", "Dark")),
            (Kind::Light, tr(p, "Claros", "Light")),
        ] {
            if ui.add(theme::choice(label, app.appearance.kind == k)).clicked() {
                app.appearance.kind = k;
            }
        }
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::PLUS, tr(p, "Criar tema", "Create theme")))).clicked() {
            create(app, &active);
        }
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::CLIPBOARD_TEXT, tr(p, "Colar tema", "Paste theme")))).clicked() {
            paste(app);
        }
    });
    ui.add_space(4.0);

    let gap = 12.0;
    let (cols, w) = widgets::grid_fit(ui.available_width(), 150.0, gap);
    if !app.appearance.show_all {
        let limit = cols * 2;
        // O tema em uso aparece mesmo com a galeria recolhida.
        if let Some(i) = items.iter().position(|i| i.0 == active).filter(|i| *i >= limit) {
            items.swap(limit - 1, i);
        }
        items.truncate(limit);
    }
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, name, seed, custom) in row {
                let r = theme_card(ui, w, name, seed, Skin::of(id), *id == active);
                if r.clicked() {
                    select(app, id);
                }
                if *custom {
                    r.on_hover_text(tr(p, "Clique com o botão direito para editar", "Right-click to edit"))
                        .context_menu(|ui| custom_menu(app, ui, id));
                }
            }
        });
    }
    let label = if app.appearance.show_all {
        tr(p, "Mostrar menos", "Show less").to_string()
    } else if p {
        format!("Ver todos os {total} temas")
    } else {
        format!("See all {total} themes")
    };
    if ui.add(theme::ghost_button(&label)).clicked() {
        app.appearance.show_all = !app.appearance.show_all;
    }
}

fn custom_menu(app: &mut App, ui: &mut Ui, id: &str) {
    use crate::ui::library_tab::menu_item;
    let p = pt(app);
    ui.set_min_width(170.0);
    if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Editar", "Edit")) {
        select(app, id);
        app.appearance.editing = Some(id.to_string());
    }
    if menu_item(ui, ic::COPY, tr(p, "Copiar tema", "Copy theme")) {
        copy(app, id);
    }
    if menu_item(ui, ic::TRASH, tr(p, "Excluir", "Delete")) {
        app.config.custom_themes.retain(|t| t.id != id);
        commit(app);
    }
}

/// Miniatura da interface nas cores do próprio tema.
fn theme_card(
    ui: &mut Ui,
    w: f32,
    name: &str,
    seed: &Seed,
    skin: Option<Skin>,
    selected: bool,
) -> egui::Response {
    let win_h = (w * 0.58).round();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, win_h + 26.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let k = Colors::from_seed(seed, None, false);
    let win = Rect::from_min_size(rect.min, vec2(w, win_h));
    let p = ui.painter().with_clip_rect(win.intersect(ui.clip_rect()));
    let fill = |r: Rect, round: u8, c: Color32| {
        p.rect_filled(r, CornerRadius::same(round), c);
    };
    fill(win, 11, k.bg);
    let bar = win_h * 0.2;
    let side = w * 0.26;
    let left = Rect::from_min_max(win.min, pos2(win.min.x + side, win.max.y - bar));
    p.rect_filled(left, CornerRadius { nw: 11, ..CornerRadius::ZERO }, k.sidebar);
    let unit = win_h / 12.0;
    for i in 0..4 {
        let y = left.min.y + unit * (1.4 + i as f32 * 1.9);
        let r = Rect::from_min_size(pos2(left.min.x + 6.0, y), vec2(side - 12.0, unit));
        fill(r, 2, if i == 0 { k.accent } else { palettes::mix(k.sidebar, k.muted, 0.55) });
    }
    let x = left.max.x + 8.0;
    let hero = Rect::from_min_max(pos2(x, win.min.y + 7.0), pos2(win.max.x - 8.0, win.min.y + win_h * 0.42));
    fill(hero, 5, k.card);
    fill(Rect::from_min_size(hero.min + vec2(6.0, 6.0), vec2(hero.width() * 0.5, unit * 0.9)), 2, k.text);
    fill(Rect::from_min_size(hero.min + vec2(6.0, 6.0 + unit * 1.5), vec2(hero.width() * 0.32, unit * 0.7)), 2, k.muted);
    let each = (hero.width() - 12.0) / 3.0;
    for i in 0..3 {
        let at = pos2(x + i as f32 * (each + 6.0), hero.max.y + 6.0);
        let c = palettes::mix(k.card, k.accent, [0.75, 0.4, 0.15][i]);
        fill(Rect::from_min_max(at, pos2(at.x + each, win.max.y - bar - 5.0)), 4, c);
    }
    let foot = Rect::from_min_max(pos2(win.min.x, win.max.y - bar), win.max);
    p.rect_filled(foot, CornerRadius { sw: 11, se: 11, ..CornerRadius::ZERO }, k.card);
    p.circle_filled(pos2(foot.min.x + side / 2.0, foot.center().y), bar * 0.3, k.accent);
    let line = Rect::from_min_max(pos2(x, foot.center().y - 1.5), pos2(foot.max.x - 10.0, foot.center().y + 1.5));
    fill(line, 1, k.border);
    fill(Rect::from_min_size(line.min, vec2(line.width() * 0.45, 3.0)), 1, k.accent);
    if let Some(skin) = skin {
        skin.paint_traveler(&p, pos2(line.min.x + line.width() * 0.45, line.center().y), 0.6, &k);
    }

    let out = ui.painter();
    let stroke = if selected {
        Stroke::new(2.5_f32, theme::accent())
    } else if resp.hovered() || resp.has_focus() {
        Stroke::new(1.5_f32, theme::text_muted())
    } else {
        Stroke::new(1.0_f32, theme::border())
    };
    out.rect_stroke(win, CornerRadius::same(11), stroke, egui::StrokeKind::Outside);
    let (font, color) = if selected {
        (theme::bold_id(13.0), theme::text())
    } else {
        (FontId::proportional(13.0), theme::text_muted())
    };
    let g = theme::elided(out, name, font, color, w - 4.0);
    out.galley(pos2(rect.min.x + 2.0, win.max.y + 7.0), g, color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    resp
}

fn accent_row(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    theme::section_label(ui, tr(p, "Cor de destaque", "Accent colour"));
    let chosen = palettes::from_hex(&app.config.accent);
    let own = app.config.theme_seed(app.config.active_palette(app.system_is_dark())).map(|s| s.accent);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let tip = tr(p, "A do tema", "Theme default");
        if swatch(ui, own.unwrap_or(theme::accent()), chosen.is_none(), Some(ic::PALETTE), tip).clicked() {
            app.config.accent.clear();
            commit(app);
        }
        for (name_pt, name_en, color) in palettes::ACCENTS {
            let tip = if p { name_pt } else { name_en };
            if swatch(ui, *color, chosen == Some(*color), None, tip).clicked() {
                app.config.accent = palettes::to_hex(*color);
                commit(app);
            }
        }
        let mut free = chosen.or(own).unwrap_or(theme::accent());
        let r = theme::color_button(ui, &mut free);
        if r.on_hover_text(tr(p, "Qualquer cor", "Any colour")).changed() {
            app.config.accent = palettes::to_hex(free);
            commit(app);
        }
    });
    ui.add_space(8.0);
    let label = tr(p, "O app inteiro nas cores da música tocando", "The whole app in the colours of the song playing");
    if theme::check(ui, &mut app.config.accent_from_cover, label).changed() {
        commit(app);
    }
    let label = tr(p, "Playlists, álbuns e artistas nas cores da capa", "Playlists, albums and artists in their cover's colours");
    if theme::check(ui, &mut app.config.cover_pages, label).changed() {
        app.config.save();
    }
    let label = tr(p, "Capa borrada no fundo do app enquanto toca", "Blurred cover behind the app while playing");
    if theme::check(ui, &mut app.config.art_background, label).changed() {
        app.config.save();
    }
}

fn swatch(ui: &mut Ui, color: Color32, selected: bool, icon: Option<&str>, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let c = rect.center();
    let r = if resp.hovered() { 13.0 } else { 12.0 };
    ui.painter().circle_filled(c, r, color);
    if selected || resp.has_focus() {
        ui.painter().circle_stroke(c, 15.0, Stroke::new(2.0_f32, theme::text()));
    }
    if let Some(i) = if selected { Some(ic::CHECK) } else { icon } {
        theme::paint_icon(ui.painter(), c, i, FontId::proportional(14.0), palettes::on_color(color));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, tip));
    resp.on_hover_text(tip)
}

// -------------------------------------------------------------------- editor

fn new_id(existing: &[CustomTheme]) -> String {
    (1..)
        .map(|n| format!("custom-{n}"))
        .find(|id| existing.iter().all(|t| t.id != *id))
        .expect("infinitos números")
}

fn add(app: &mut App, name: String, seed: Seed) {
    let id = new_id(&app.config.custom_themes);
    app.config.custom_themes.insert(0, CustomTheme { id: id.clone(), name, seed });
    select(app, &id);
    app.appearance.editing = Some(id);
}

/// Parte do tema em uso, já com o destaque que está na tela.
fn create(app: &mut App, from: &str) {
    let p = pt(app);
    let Some(mut seed) = app.config.theme_seed(from) else { return };
    if let Some(a) = palettes::from_hex(&app.config.accent) {
        seed.accent = a;
    }
    let n = app.config.custom_themes.len() + 1;
    add(app, if p { format!("Meu tema {n}") } else { format!("My theme {n}") }, seed);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Shared {
    name: String,
    #[serde(flatten)]
    seed: Seed,
}

fn encode(t: &CustomTheme) -> String {
    serde_json::to_string(&Shared { name: t.name.clone(), seed: t.seed }).unwrap_or_default()
}

fn decode(s: &str) -> Option<(String, Seed)> {
    let t: Shared = serde_json::from_str(s.trim()).ok()?;
    let name: String = t.name.chars().filter(|c| !c.is_control()).take(40).collect();
    Some((name, t.seed))
}

fn copy(app: &mut App, id: &str) {
    let p = pt(app);
    if let Some(t) = app.config.custom_themes.iter().find(|t| t.id == id) {
        if theme::set_clipboard(&encode(t)) {
            app.toast(tr(p, "Tema copiado. Mande para quem quiser.", "Theme copied. Share it with anyone."), false);
        }
    }
}

fn paste(app: &mut App) {
    let p = pt(app);
    match theme::paste_clipboard().as_deref().and_then(decode) {
        Some((name, seed)) => add(app, name, seed),
        None => app.toast(
            tr(p, "Não há um tema copiado. Use “Copiar tema” num tema criado.", "No theme on the clipboard. Use “Copy theme” on a created theme."),
            true,
        ),
    }
}

/// Janela do editor. As mudanças aparecem no app inteiro na hora.
pub fn render_editor(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.appearance.editing.clone() else { return };
    let p = pt(app);
    let Some(i) = app.config.custom_themes.iter().position(|t| t.id == id) else {
        app.appearance.editing = None;
        return;
    };
    let mut t = app.config.custom_themes[i].clone();
    let (mut open, mut done, mut do_copy) = (true, false, false);
    egui::Window::new(tr(p, "Editar tema", "Edit theme"))
        .id(egui::Id::unique("editor-de-tema"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().right_top() + vec2(-380.0, 70.0))
        .show(ctx, |ui| {
            ui.set_width(300.0);
            ui.add(egui::TextEdit::singleline(&mut t.name).hint_text(tr(p, "Nome", "Name")).desired_width(f32::INFINITY));
            ui.add_space(4.0);
            let s = &mut t.seed;
            for (label, color) in [
                (tr(p, "Fundo", "Background"), &mut s.bg),
                (tr(p, "Cartões", "Cards"), &mut s.card),
                (tr(p, "Texto", "Text"), &mut s.text),
                (tr(p, "Texto secundário", "Secondary text"), &mut s.muted),
                (tr(p, "Destaque", "Accent"), &mut s.accent),
                (tr(p, "Alertas e exclusão", "Alerts and delete"), &mut s.danger),
            ] {
                ui.horizontal(|ui| {
                    theme::color_button(ui, color);
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(palettes::to_hex(*color)).size(12.0).color(theme::text_muted()));
                    });
                });
            }
            let low = palettes::contrast(s.text, s.bg).min(palettes::contrast(s.text, s.card)) < palettes::AA;
            if low {
                let warn = tr(p, "Texto e fundo estão próximos demais: vai ser difícil de ler.", "Text and background are too close: this will be hard to read.");
                ui.add(egui::Label::new(RichText::new(format!("{}  {warn}", ic::WARNING)).color(theme::danger())).wrap());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                done = ui.add(theme::accent_button(tr(p, "Pronto", "Done"))).clicked();
                do_copy = ui.add(theme::ghost_button(tr(p, "Copiar tema", "Copy theme"))).clicked();
            });
        });
    if t != app.config.custom_themes[i] {
        // O destaque escolhido à parte esconderia a cor que está sendo editada.
        if t.seed.accent != app.config.custom_themes[i].seed.accent {
            app.config.accent.clear();
        }
        app.config.custom_themes[i] = t;
        select(app, &id);
    }
    if do_copy {
        copy(app, &id);
    }
    if done || !open {
        app.appearance.editing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_theme_round_trips_and_rejects_garbage() {
        let t = CustomTheme {
            id: "custom-1".into(),
            name: "Pôr do sol".into(),
            seed: palettes::by_id("nord").unwrap().seed,
        };
        let code = encode(&t);
        assert_eq!(decode(&format!("  {code}\n")), Some((t.name.clone(), t.seed)));
        for bad in ["", "oi", "{}", r##"{"name":"x","bg":"#12"}"##] {
            assert!(decode(bad).is_none(), "{bad}");
        }
        assert_eq!(new_id(&[t]), "custom-2");
    }
}
