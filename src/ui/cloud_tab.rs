use crate::app::App;
use crate::ui::i18n::Lang;
use crate::ui::theme;

pub fn render(app: &mut App, _ctx: &egui::Context, ui: &mut egui::Ui) {
    let s = crate::ui::i18n::s(app.config.lang);
    let pt = app.config.lang == Lang::Pt;

    theme::page_header(
        ui,
        s.nav_cloud,
        if pt {
            "Copie cada download para a pasta do Google Drive, OneDrive ou Dropbox."
        } else {
            "Copy every download to your Google Drive, OneDrive or Dropbox folder."
        },
    );
    ui.add_space(20.0);

    let mut changed = false;

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut enabled = app.config.copy_to_cloud;
        let label = if pt { "Enviar cópia para a nuvem ao concluir" } else { "Send a copy to the cloud when finished" };
        if theme::check(ui, &mut enabled, label).changed() {
            app.config.copy_to_cloud = enabled;
            changed = true;
        }

        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(if pt { "Pasta da nuvem" } else { "Cloud folder" })
                .color(theme::text_muted())
                .size(12.0)
                .family(theme::bold()),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // Da direita para a esquerda: o botão encosta na margem e o campo leva o resto.
            ui.spacing_mut().interact_size.y = 38.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let choose = if pt { "\u{e24a}  Escolher" } else { "\u{e24a}  Choose" };
                if ui.add(theme::ghost_button(choose)).clicked() {
                    if let Some(picked) = rfd::FileDialog::new().pick_folder() {
                        app.config.cloud_folder = picked.to_string_lossy().to_string();
                        changed = true;
                    }
                }
                let hint = if pt { concat!("Ex.: G:\\Meu Drive\\", brand!()) } else { concat!("e.g. G:\\My Drive\\", brand!()) };
                let field = egui::TextEdit::singleline(&mut app.config.cloud_folder)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint)
                    .text_color(theme::text());
                changed |= ui.add(field).changed();
            });
        });
    });

    ui.add_space(12.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new(if pt {
                "Onde fica a pasta de cada serviço"
            } else {
                "Where each service's folder is"
            })
            .color(theme::text_muted())
            .size(12.0)
            .family(theme::bold()),
        );
        ui.add_space(4.0);

        let bullet = |ui: &mut egui::Ui, name: &str, desc: &str| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    egui::RichText::new(format!("{name}:"))
                        .color(theme::text())
                        .size(12.0)
                        .family(theme::bold()),
                );
                ui.label(
                    egui::RichText::new(desc)
                        .color(theme::text_muted())
                        .size(12.0),
                );
            });
            ui.add_space(3.0);
        };

        if pt {
            bullet(
                ui,
                "Google Drive",
                "instale o Google Drive para computador e use G:\\Meu Drive (confira a letra no Explorador).",
            );
            bullet(ui, "OneDrive", "já vem no Windows. Use C:\\Users\\você\\OneDrive");
            bullet(ui, "Dropbox", "instale o app e use C:\\Users\\você\\Dropbox");
        } else {
            bullet(
                ui,
                "Google Drive",
                "install Google Drive for desktop and use G:\\My Drive (check the letter in Explorer).",
            );
            bullet(ui, "OneDrive", "built into Windows. Use C:\\Users\\you\\OneDrive");
            bullet(ui, "Dropbox", "install the app and use C:\\Users\\you\\Dropbox");
        }
    });

    if app.config.copy_to_cloud && app.config.cloud_folder.trim().is_empty() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(if pt {
                "\u{e4e0} Defina a pasta da nuvem para a cópia funcionar."
            } else {
                "\u{e4e0} Set the cloud folder for copying to work."
            })
            .color(theme::danger())
            .size(12.0),
        );
    }

    if changed {
        app.config.save();
    }
}
