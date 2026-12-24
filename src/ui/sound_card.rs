//! "Controles de volume": normalização, nível e o equalizador de seis faixas.

use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::music::sound::{self, BANDS, BUILTIN, LABELS, Level, MAX_CROSSFADE_SECS, RANGE_DB};
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::tr;

const GRAPH_H: f32 = 232.0;
const AXIS_W: f32 = 52.0;
const LABEL_H: f32 = 26.0;

/// Saídas de som ligadas, lidas fora da interface.
#[derive(Default)]
pub struct Outputs {
    list: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    read_at: Option<std::time::Instant>,
}

impl Outputs {
    /// Relê de tempos em tempos enquanto a tela está aberta: fones vão e vêm.
    fn read(&mut self, ctx: &egui::Context) -> Vec<(String, String)> {
        if self.read_at.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.read_at = Some(std::time::Instant::now());
            let (slot, ctx) = (self.list.clone(), ctx.clone());
            std::thread::spawn(move || {
                *slot.lock().unwrap() = crate::music::player::devices();
                ctx.request_repaint();
            });
        }
        self.list.lock().unwrap().clone()
    }
}

fn output(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    let list = app.outputs.read(ui.ctx());
    let auto = tr(p, "Padrão do sistema", "System default");
    let c = &app.config;
    let on = list.iter().any(|d| d.0 == c.output_device);
    let now = match (c.output_device.is_empty(), on || list.is_empty()) {
        (true, _) => auto.to_string(),
        (_, true) => c.output_name.clone(),
        _ if p => format!("{} (desligada)", c.output_name),
        _ => format!("{} (off)", c.output_name),
    };
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(p, "Saída de som", "Audio output"));
        ui.add_space(6.0);
        let width = 320.0_f32.min(ui.available_width());
        egui::ComboBox::from_id_salt("saida-de-som").width(width).truncate().selected_text(now).show_ui(ui, |ui| {
            if ui.selectable_label(app.config.output_device.is_empty(), auto).clicked() {
                picked = Some(Default::default());
            }
            for d in &list {
                if ui.selectable_label(app.config.output_device == d.0, &d.1).clicked() {
                    picked = Some(d.clone());
                }
            }
        });
    });
    note(ui, tr(p, "Se a saída escolhida for desligada, o som volta para a padrão.", "If the chosen output is unplugged, sound goes back to the default one."));
    if let Some((id, name)) = picked {
        app.music.set_device(Some(id.clone()).filter(|x| !x.is_empty()));
        (app.config.output_device, app.config.output_name) = (id, name);
        change.save = true;
    }
}

/// O que mudou neste quadro: aplicar já, e gravar quando a pessoa soltar.
#[derive(Default)]
struct Change {
    apply: bool,
    save: bool,
}

impl Change {
    fn done(&mut self) {
        self.apply = true;
        self.save = true;
    }
}

pub fn render(app: &mut App, ui: &mut Ui) {
    let p = app.config.lang == Lang::Pt;
    let mut change = Change::default();
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Controles de volume", "Volume controls"));
        ui.add_space(6.0);
        normalization(app, ui, p, &mut change);
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        crossfade(app, ui, p, &mut change);
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        if theme::check(ui, &mut app.config.sound.eq_on, tr(p, "Equalizador", "Equalizer")).changed() {
            change.done();
        }
        if app.config.sound.eq_on {
            ui.add_space(10.0);
            presets(app, ui, p, &mut change);
            ui.add_space(8.0);
            graph(app, ui, p, &mut change);
        } else {
            note(ui, tr(p, "Reforce ou reduza graves, médios e agudos.", "Boost or cut bass, mids and treble."));
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        output(app, ui, p, &mut change);
    });
    ui.add_space(16.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Entre uma música e outra", "Between songs"));
        ui.add_space(6.0);
        passage(app, ui, p, &mut change);
    });
    if change.apply {
        app.music.set_sound(app.config.sound.live());
    }
    if change.save {
        app.config.save();
    }
}

fn normalization(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    let label = tr(p, "Normalização de volume", "Volume normalization");
    if theme::check(ui, &mut app.config.sound.normalize, label).changed() {
        change.done();
    }
    note(ui, tr(p, "Define o mesmo nível de volume para tudo o que tocar.", "Plays everything at the same loudness."));
    ui.add_space(6.0);
    let on = app.config.sound.normalize;
    ui.add_enabled_ui(on, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(p, "Nível de volume", "Volume level"));
            ui.add_space(6.0);
            for (level, label) in [
                (Level::Quiet, tr(p, "Baixo", "Quiet")),
                (Level::Normal, "Normal"),
                (Level::Loud, tr(p, "Alto", "Loud")),
            ] {
                let selected = app.config.sound.level == level;
                if ui.add(theme::choice(label, selected)).clicked() && !selected {
                    app.config.sound.level = level;
                    change.done();
                }
            }
        });
        note(ui, tr(p, "Escolha conforme o ambiente. O volume alto pode reduzir a qualidade do áudio.", "Pick what suits the room. Loud may reduce audio quality."));
    });
}

fn crossfade(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(p, "Crossfade entre músicas", "Crossfade between songs"));
        ui.add_space(6.0);
        let slider = egui::Slider::new(&mut app.config.sound.crossfade_secs, 0..=MAX_CROSSFADE_SECS)
            .custom_formatter(move |v, _| match v as u8 {
                0 => tr(p, "Desligado", "Off").to_string(),
                s => format!("{s} s"),
            });
        let r = ui.add(slider);
        // Aplica enquanto arrasta; grava ao soltar.
        change.apply |= r.changed();
        change.save |= r.drag_stopped() || (r.changed() && !r.dragged());
    });
    note(
        ui,
        tr(
            p,
            "Desligado, uma música emenda na outra sem pausa. Ligado, a próxima entra por cima do final.",
            "Off, one song follows the other with no pause. On, the next one fades in over the ending.",
        ),
    );
}

/// Como uma música dá lugar à outra.
fn passage(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    let label = tr(p, "Transição sem silêncios", "Skip silences between songs");
    if theme::check(ui, &mut app.config.sound.smart, label).changed() {
        change.done();
    }
    note(ui, tr(p, "Pula o silêncio no fim e no começo e mistura mais quando ritmo e tom combinam. Precisa do som medido. Músicas seguidas do mesmo álbum não mudam.", "Skips silence at the end and start, and blends more when tempo and key match. Needs measured sound. Consecutive album tracks stay as they are."));
    ui.add_space(6.0);
    let label = tr(p, "Aleatório sem repetir artistas e recentes", "Shuffle avoids repeating artists and recent songs");
    if theme::check(ui, &mut app.config.fresh_shuffle, label).changed() {
        app.music.set_fresh_shuffle(app.config.fresh_shuffle);
        change.save = true;
    }
}

/// Nome do que está nas faixas agora, e se é uma predefinição da pessoa.
fn current_preset(s: &sound::Settings, p: bool) -> (String, Option<usize>) {
    if let Some(b) = BUILTIN.iter().find(|b| sound::same_gains(&b.gains, &s.gains)) {
        return (tr(p, b.pt, b.en).to_string(), None);
    }
    match s.presets.iter().position(|u| sound::same_gains(&u.gains, &s.gains)) {
        Some(i) => (s.presets[i].name.clone(), Some(i)),
        None => ("Manual".to_string(), None),
    }
}

fn presets(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    let naming_id = egui::Id::unique("eq-preset-name");
    let naming: Option<String> = ui.data_mut(|d| d.get_temp(naming_id));
    let (name, mine) = current_preset(&app.config.sound, p);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(p, "Predefinições", "Presets")).color(theme::text_muted()));
        let mut picked = None;
        egui::ComboBox::from_id_salt("eq-preset").width(190.0).selected_text(&name).show_ui(ui, |ui| {
            for b in &BUILTIN {
                let label = tr(p, b.pt, b.en);
                if ui.selectable_label(name == label, label).clicked() {
                    picked = Some(b.gains);
                }
            }
            if !app.config.sound.presets.is_empty() {
                ui.separator();
            }
            for u in &app.config.sound.presets {
                if ui.selectable_label(name == u.name, &u.name).clicked() {
                    picked = Some(u.gains);
                }
            }
        });
        if let Some(gains) = picked {
            app.config.sound.gains = gains;
            change.done();
        }
        if ui.add(theme::ghost_button(tr(p, "Salvar predefinição", "Save preset"))).clicked() {
            ui.data_mut(|d| d.insert_temp(naming_id, String::new()));
        }
        if ui.add(theme::ghost_button(tr(p, "Redefinir", "Reset"))).clicked() {
            app.config.sound.gains = [0.0; BANDS];
            change.done();
        }
        if let Some(i) = mine {
            if ui.add(theme::ghost_button(tr(p, "Excluir predefinição", "Delete preset"))).clicked() {
                app.config.sound.presets.remove(i);
                change.save = true;
            }
        }
    });
    let Some(mut typed) = naming else { return };
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        let hint = tr(p, "Nome da predefinição", "Preset name");
        let field = ui.add(egui::TextEdit::singleline(&mut typed).hint_text(hint).desired_width(220.0).char_limit(40));
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !typed.trim().is_empty();
        let save = ui.add_enabled(ready, theme::accent_button(tr(p, "Salvar", "Save"))).clicked();
        let cancel = ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked();
        if (save || entered) && app.config.sound.save_preset(&typed) {
            change.save = true;
            ui.data_mut(|d| d.remove::<String>(naming_id));
        } else if cancel {
            ui.data_mut(|d| d.remove::<String>(naming_id));
        } else {
            ui.data_mut(|d| d.insert_temp(naming_id, typed.clone()));
        }
    });
}

fn graph(app: &mut App, ui: &mut Ui, p: bool, change: &mut Change) {
    let width = ui.available_width().min(720.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, GRAPH_H), Sense::hover());
    let plot = Rect::from_min_max(pos2(area.left() + AXIS_W, area.top() + 14.0), pos2(area.right() - 8.0, area.bottom() - LABEL_H));
    let step = plot.width() / BANDS as f32;
    let x = |i: usize| plot.left() + step * (i as f32 + 0.5);
    let y = |db: f32| plot.center().y - db / RANGE_DB * plot.height() / 2.0;

    // Arrastar em qualquer altura da coluna ajusta a faixa dela.
    let mut active = None;
    for i in 0..BANDS {
        let column = Rect::from_min_size(pos2(plot.left() + step * i as f32, area.top()), vec2(step, GRAPH_H - LABEL_H));
        let r = ui.interact(column, ui.scope_id().with(("faixa", i)), Sense::click_and_drag());
        let mut db = app.config.sound.gains[i];
        if r.double_clicked() {
            db = 0.0;
            change.done();
        } else if r.dragged() || r.clicked() {
            if let Some(at) = r.interact_pointer_pos() {
                db = snap((plot.center().y - at.y) / (plot.height() / 2.0) * RANGE_DB);
                change.apply = true;
                change.save |= r.clicked();
            }
        }
        if r.drag_stopped() {
            change.save = true;
        }
        if r.clicked() || r.drag_started() {
            r.request_focus();
        }
        if r.has_focus() {
            // As setas são do controle, não da troca de foco.
            let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
            let step = ui.input(|input| {
                input.num_presses(egui::Key::ArrowUp) as f32
                    - input.num_presses(egui::Key::ArrowDown) as f32
            });
            if step != 0.0 {
                db = snap(db + step);
                change.done();
            }
        }
        app.config.sound.gains[i] = db;
        let label = format!("{} {}", tr(p, "Faixa", "Band"), LABELS[i]);
        r.widget_info(|| egui::WidgetInfo::slider(true, db as f64, &label));
        if r.hovered() || r.dragged() || r.has_focus() {
            active = Some(i);
        }
        r.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    }

    let painter = ui.painter();
    painter.rect_filled(area, 8, theme::bg_input());
    let grid = Stroke::new(1.0_f32, theme::border());
    let small = FontId::proportional(12.0);
    for i in 0..BANDS {
        painter.vline(x(i), plot.y_range(), grid);
        painter.text(pos2(x(i), area.bottom() - LABEL_H / 2.0), Align2::CENTER_CENTER, LABELS[i], small.clone(), theme::text_muted());
    }
    painter.hline(plot.x_range(), plot.center().y, grid);
    for (db, text) in [(RANGE_DB, "+12dB"), (0.0, "0dB"), (-RANGE_DB, "-12dB")] {
        painter.text(pos2(area.left() + AXIS_W - 8.0, y(db)), Align2::RIGHT_CENTER, text, small.clone(), theme::text_muted());
    }

    let points: Vec<Pos2> = (0..BANDS).map(|i| pos2(x(i), y(app.config.sound.gains[i]))).collect();
    // Preenchimento que some em direção à base.
    let tint = theme::accent();
    let top = Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), 150);
    let mut fill = Mesh::default();
    for point in &points {
        let first = fill.vertices.len() as u32;
        fill.colored_vertex(*point, top);
        fill.colored_vertex(pos2(point.x, plot.bottom()), Color32::TRANSPARENT);
        if first > 0 {
            fill.add_triangle(first - 2, first - 1, first);
            fill.add_triangle(first - 1, first + 1, first);
        }
    }
    painter.add(Shape::mesh(fill));
    painter.add(Shape::line(points.clone(), Stroke::new(2.5_f32, tint)));
    for (i, point) in points.iter().enumerate() {
        let on = active == Some(i);
        painter.circle(*point, if on { 8.0 } else { 6.0 }, theme::text(), Stroke::new(2.0_f32, tint));
        if on {
            let db = app.config.sound.gains[i];
            let up = db <= RANGE_DB - 4.0;
            let at = *point + vec2(0.0, if up { -12.0 } else { 12.0 });
            let align = if up { Align2::CENTER_BOTTOM } else { Align2::CENTER_TOP };
            painter.text(at, align, format!("{db:+.1} dB"), theme::bold_id(12.5), theme::text());
        }
    }
    note(ui, tr(p, "Arraste os pontos. Dois cliques zeram uma faixa.", "Drag the points. Double-click resets a band."));
}

/// Meio decibel de passo, dentro do alcance.
fn snap(db: f32) -> f32 {
    sound::clamp_db((db * 2.0).round() / 2.0)
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).size(13.0).color(theme::text_muted())).wrap());
}
