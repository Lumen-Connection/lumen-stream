//! Playlists automáticas por regras: os cartões, a página e o editor.

use egui::{RichText, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::music::rules::{Field, Op, Order, Rule, RulePlaylist, RuleSet};
use crate::ui::i18n::Lang;
use crate::ui::library_tab::{self, dialog, menu_item};
use crate::ui::widgets::{self, CoverRef, tr};
use crate::ui::{palettes, theme};

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

pub fn cover(app: &App, id: i64) -> CoverRef {
    let base = palettes::mix(theme::accent(), theme::text_muted(), 0.7);
    let art = app.music.rule_ids(id).first().and_then(|t| app.music.track(*t)).and_then(|t| CoverRef::track(t).art);
    CoverRef { art, colors: (base, palettes::mix(base, egui::Color32::BLACK, 0.45)), icon: ic::FUNNEL, round: false }
}

pub fn cards(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    let lists = app.music.rule_lists.clone();
    let mut left = &lists[..];
    while !left.is_empty() {
        widgets::card_row(ui, 172.0, |ui, cols, w| {
            let (now, rest) = left.split_at(cols.min(left.len()));
            left = rest;
            for r in now {
                let ids = app.music.rule_ids(r.id).to_vec();
                let total = ids.iter().filter_map(|i| app.music.track(*i)).map(|t| t.duration_ms).sum();
                let cover = cover(app, r.id);
                let c = widgets::cover_card(ui, &mut app.music.covers, w, &cover, &r.name, &widgets::summary(p, ids.len(), total));
                if c.play && !ids.is_empty() {
                    app.music.play_all(ids, &r.name);
                } else if c.open || c.play {
                    open(app, r.id);
                }
                if let Some(resp) = c.response {
                    egui::Popup::context_menu(&resp).show(|ui| menu(app, ui, r));
                }
            }
        });
    }
    ui.add_space(4.0);
    let new = format!("{}  {}", ic::FUNNEL, tr(p, "Criar uma por regras", "Create one from rules"));
    if ui.add(theme::ghost_button(&new)).clicked() {
        app.lib.rule_edit = Some(RulePlaylist { id: 0, name: String::new(), set: RuleSet::default() });
    }
}

pub fn open(app: &mut App, id: i64) {
    app.go(Tab::Playlists);
    app.lib.open_rule = Some(id);
}

fn menu(app: &mut App, ui: &mut Ui, r: &RulePlaylist) {
    let p = pt(app);
    ui.set_min_width(200.0);
    let ids = app.music.rule_ids(r.id).to_vec();
    if menu_item(ui, ic::QUEUE, tr(p, "Adicionar à fila", "Add to queue")) {
        app.music.enqueue(&ids, false);
    }
    if menu_item(ui, ic::PENCIL_SIMPLE, tr(p, "Editar regras…", "Edit rules…")) {
        app.lib.rule_edit = Some(r.clone());
    }
    if menu_item(ui, ic::PLAYLIST, tr(p, "Guardar como playlist comum", "Save as a regular playlist")) {
        if let Ok(id) = app.music.lib.create_playlist(&r.name) {
            app.music.lib.add_to_playlist(id, &ids);
            library_tab::open_playlist(app, id);
        }
    }
    if menu_item(ui, ic::EXPORT, tr(p, "Exportar .m3u8…", "Export .m3u8…")) {
        library_tab::export_m3u(app, &r.name, &ids);
    }
    ui.separator();
    if menu_item(ui, ic::TRASH, tr(p, "Excluir", "Delete")) {
        app.music.lib.delete_rule_playlist(r.id);
        app.toast(tr(p, "Automática excluída. As músicas continuam na biblioteca.", "Automatic playlist deleted. The songs stay in your library."), false);
    }
}

pub fn render_page(app: &mut App, ui: &mut Ui, id: i64) {
    let p = pt(app);
    let Some(r) = app.music.rule_lists.iter().find(|r| r.id == id).cloned() else {
        app.lib.open_rule = None;
        return;
    };
    if library_tab::back(ui, "Playlists") {
        app.lib.open_rule = None;
        return;
    }
    let ids = app.music.rule_ids(id).to_vec();
    let cover = cover(app, id);
    if let Some(more) = library_tab::hero(app, ui, &cover, tr(p, "Automática", "Automatic"), &r.name, &ids, None) {
        egui::Popup::menu(&more).show(|ui| menu(app, ui, &r));
    }
    ui.add_space(14.0);
    ui.horizontal_wrapped(|ui| {
        library_tab::search_box(app, ui, 260.0);
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::PENCIL_SIMPLE, tr(p, "Editar regras", "Edit rules")))).clicked() {
            app.lib.rule_edit = Some(r.clone());
        }
    });
    ui.add_space(8.0);
    if ids.is_empty() {
        let hint = tr(p, "Nenhuma música combina com as regras agora.", "No song matches the rules right now.");
        return widgets::empty_state(ui, ic::FUNNEL, tr(p, "Nada por aqui", "Nothing here"), hint);
    }
    let ids = library_tab::filter_ids(app, ids);
    library_tab::track_list(app, ui, &ids, &r.name, None);
}

fn field_name(f: Field, p: bool) -> &'static str {
    match f {
        Field::Genre => tr(p, "Gênero", "Genre"),
        Field::Artist => tr(p, "Artista", "Artist"),
        Field::Album => tr(p, "Álbum", "Album"),
        Field::Title => tr(p, "Título", "Title"),
        Field::Year => tr(p, "Ano", "Year"),
        Field::Bpm => "BPM",
        Field::Minutes => tr(p, "Minutos", "Minutes"),
        Field::Plays => tr(p, "Reproduções", "Plays"),
        Field::Played => tr(p, "Ouvida (dias)", "Played (days)"),
        Field::Added => tr(p, "Adicionada (dias)", "Added (days)"),
        Field::Liked => tr(p, "Curtida", "Liked"),
    }
}

fn op_name(o: Op, p: bool) -> &'static str {
    match o {
        Op::Contains => tr(p, "contém", "contains"),
        Op::Lacks => tr(p, "não contém", "doesn't contain"),
        Op::AtLeast => tr(p, "a partir de", "at least"),
        Op::AtMost => tr(p, "até", "at most"),
        Op::Within => tr(p, "nos últimos", "in the last"),
        Op::Before => tr(p, "não nos últimos", "not in the last"),
        Op::Yes => tr(p, "sim", "yes"),
        Op::No => tr(p, "não", "no"),
    }
}

fn order_name(o: Order, p: bool) -> &'static str {
    match o {
        Order::Newest => tr(p, "Mais novas", "Newest"),
        Order::MostPlayed => tr(p, "Mais tocadas", "Most played"),
        Order::Oldest => tr(p, "Há mais tempo sem tocar", "Longest unplayed"),
        Order::Title => tr(p, "Título", "Title"),
        Order::Shuffled => tr(p, "Misturadas a cada dia", "Shuffled daily"),
    }
}

pub fn render_editor(app: &mut App, ctx: &egui::Context) {
    let Some(mut r) = app.lib.rule_edit.take() else { return };
    let p = pt(app);
    let matches = r.set.ids(&app.music.tracks, &app.music.artists, crate::music::library::now_ms()).len();
    let (out, close) = dialog(ctx, "editar-regras", 560.0, |ui| {
        ui.label(theme::title(tr(p, "Playlist automática", "Automatic playlist"), 19.0));
        let hint = tr(p, "Ela se atualiza sozinha com as músicas que combinam com as regras.", "It updates on its own with the songs that match the rules.");
        ui.add(egui::Label::new(RichText::new(hint).color(theme::text_muted())).wrap());
        ui.add(
            egui::TextEdit::singleline(&mut r.name)
                .hint_text(tr(p, "Nome", "Name"))
                .desired_width(f32::INFINITY)
                .margin(vec2(12.0, 9.0)),
        );
        ui.horizontal(|ui| {
            for (all, label) in [(true, tr(p, "Todas as regras", "All rules")), (false, tr(p, "Qualquer uma", "Any rule"))] {
                if ui.add(theme::choice(label, r.set.all == all)).clicked() {
                    r.set.all = all;
                }
            }
        });
        let height = (ctx.content_rect().height() - 370.0).clamp(60.0, 260.0);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| rows(ui, &mut r.set.rules, p));
        if ui.add(theme::ghost_button(&format!("{}  {}", ic::PLUS, tr(p, "Outra regra", "Another rule")))).clicked() {
            r.set.rules.push(RuleSet::default().rules[0].clone());
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(p, "Ordem", "Order"));
            egui::ComboBox::from_id_salt("ordem").width(180.0).selected_text(order_name(r.set.order, p)).show_ui(ui, |ui| {
                for o in [Order::Newest, Order::MostPlayed, Order::Oldest, Order::Title, Order::Shuffled] {
                    ui.selectable_value(&mut r.set.order, o, order_name(o, p));
                }
            });
            ui.label(tr(p, "Máximo", "Limit"));
            let none = tr(p, "sem limite", "no limit").to_string();
            ui.add(egui::DragValue::new(&mut r.set.limit).range(0..=1000).custom_formatter(move |n, _| {
                if n == 0.0 { none.clone() } else { format!("{n:.0}") }
            }));
        });
        ui.add_space(4.0);
        let mut out = None;
        ui.horizontal(|ui| {
            let ready = !r.name.trim().is_empty() && r.set.rules.iter().any(|x| !x.blank());
            if ui.add_enabled(ready, theme::accent_button(tr(p, "Salvar", "Save"))).clicked() {
                out = Some(true);
            }
            if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                out = Some(false);
            }
            let n = match (p, matches) {
                (true, 1) => "1 música combina agora".to_string(),
                (true, n) => format!("{n} músicas combinam agora"),
                (false, 1) => "1 song matches now".to_string(),
                (false, n) => format!("{n} songs match now"),
            };
            ui.label(RichText::new(n).color(theme::text_muted()));
        });
        out
    });
    match out.or(close.then_some(false)) {
        Some(true) => {
            r.name = r.name.trim().to_string();
            r.set.rules.retain(|x| !x.blank());
            let id = app.music.lib.save_rule_playlist(&r);
            open(app, id);
        }
        Some(false) => {}
        None => app.lib.rule_edit = Some(r),
    }
}

fn rows(ui: &mut Ui, rules: &mut Vec<Rule>, p: bool) {
    let mut remove = None;
    let many = rules.len() > 1;
    for (i, r) in rules.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("campo").width(140.0).selected_text(field_name(r.field, p)).show_ui(ui, |ui| {
                    for f in Field::ALL {
                        if ui.selectable_label(r.field == f, field_name(f, p)).clicked() && r.field != f {
                            r.field = f;
                            r.op = f.ops()[0];
                            r.value.clear();
                        }
                    }
                });
                egui::ComboBox::from_id_salt("condição").width(130.0).selected_text(op_name(r.op, p)).show_ui(ui, |ui| {
                    for o in r.field.ops() {
                        ui.selectable_value(&mut r.op, *o, op_name(*o, p));
                    }
                });
                let w = (ui.available_width() - 40.0).max(60.0);
                if r.field != Field::Liked {
                    let hint = match r.field {
                        Field::Genre => "Rock",
                        Field::Year => "1990",
                        Field::Bpm => "120",
                        Field::Played | Field::Added => "90",
                        Field::Minutes => "4",
                        Field::Plays => "10",
                        _ => "",
                    };
                    ui.add(egui::TextEdit::singleline(&mut r.value).hint_text(hint).desired_width(w).margin(vec2(10.0, 6.0)));
                }
                if many && theme::icon_button(ui, ic::X, 15.0, false, tr(p, "Tirar regra", "Remove rule")).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        rules.remove(i);
    }
}
