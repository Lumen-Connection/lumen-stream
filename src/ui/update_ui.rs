//! UI do autoatualizador: faixa de aviso no topo e cartão em Configurações.

use crate::app::App;
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::updater::{UpdateState, CURRENT_VERSION};

/// Faixa no topo da janela quando há versão nova. Deve ser chamada antes dos
/// painéis laterais/central (o egui reserva o espaço na ordem de criação).
pub fn render_banner(app: &mut App, root: &mut egui::Ui) {
    let ctx = &root.ctx().clone();
    let state = app.app_update.lock().unwrap().clone();
    let pt = app.config.lang == Lang::Pt;
    let show = match &state {
        UpdateState::Available(info) => {
            !app.update_banner_closed && info.version != app.config.skipped_version
        }
        UpdateState::Downloading { .. } | UpdateState::Ready { .. } => true,
        _ => false,
    };
    if !show {
        return;
    }

    let mut action: Option<BannerAction> = None;
    egui::Panel::top("app_update_banner")
        .frame(
            egui::Frame::NONE
                .fill(theme::accent_soft())
                .inner_margin(egui::Margin::symmetric(16, 8)),
        )
        .show(root, |ui| {
            ui.horizontal_wrapped(|ui| match &state {
                UpdateState::Available(info) => {
                    ui.label(
                        egui::RichText::new(if pt {
                            format!(concat!("\u{e6a2} ", brand!(), " {} disponível (você tem a {})"), info.version, CURRENT_VERSION)
                        } else {
                            format!(concat!("\u{e6a2} ", brand!(), " {} is available (you have {})"), info.version, CURRENT_VERSION)
                        })
                        .color(theme::text())
                        .family(theme::bold()),
                    );
                    ui.add_space(8.0);
                    if ui
                        .add(theme::accent_button(if pt { "Atualizar" } else { "Update" }))
                        .clicked()
                    {
                        action = Some(BannerAction::Download);
                    }
                    if !info.page_url.is_empty()
                        && ui
                            .add(theme::ghost_button(if pt { "Novidades" } else { "What's new" }))
                            .clicked()
                    {
                        let _ = open::that(&info.page_url);
                    }
                    if ui
                        .add(theme::ghost_button(if pt { "Pular esta versão" } else { "Skip this version" }))
                        .clicked()
                    {
                        action = Some(BannerAction::Skip(info.version.clone()));
                    }
                    if ui.add(theme::ghost_button("\u{e4f6}")).on_hover_text(if pt { "Lembrar depois" } else { "Remind me later" }).clicked() {
                        action = Some(BannerAction::Close);
                    }
                }
                UpdateState::Downloading { version, progress } => {
                    ui.label(
                        egui::RichText::new(if pt {
                            format!("Baixando a versão {version}…")
                        } else {
                            format!("Downloading version {version}…")
                        })
                        .color(theme::text()),
                    );
                    ui.add(
                        egui::ProgressBar::new(*progress)
                            .desired_width(220.0)
                            .show_percentage(),
                    );
                }
                UpdateState::Ready { version, .. } => {
                    ui.label(
                        egui::RichText::new(if pt {
                            format!("\u{e184} Versão {version} baixada e verificada. O app vai fechar e reabrir atualizado.")
                        } else {
                            format!("\u{e184} Version {version} downloaded and verified. The app will close and reopen updated.")
                        })
                        .color(theme::text())
                        .family(theme::bold()),
                    );
                    ui.add_space(8.0);
                    let busy = app.busy_for_update();
                    let btn = ui.add_enabled(
                        !busy,
                        theme::accent_button(if pt { "Reiniciar e atualizar" } else { "Restart and update" }),
                    );
                    if busy {
                        btn.on_disabled_hover_text(if pt {
                            "Aguarde os downloads em andamento terminarem."
                        } else {
                            "Wait for the running downloads to finish."
                        });
                    } else if btn.clicked() {
                        action = Some(BannerAction::Apply);
                    }
                }
                _ => {}
            });
        });

    match action {
        Some(BannerAction::Download) => app.download_app_update(),
        Some(BannerAction::Apply) => app.apply_app_update(ctx),
        Some(BannerAction::Skip(v)) => {
            app.config.skipped_version = v;
            app.config.save();
        }
        Some(BannerAction::Close) => app.update_banner_closed = true,
        None => {}
    }
}

enum BannerAction {
    Download,
    Apply,
    Skip(String),
    Close,
}

/// Cartão "Atualizações do app" em Configurações.
pub fn settings_card(ui: &mut egui::Ui, app: &mut App, changed: &mut bool) {
    let pt = app.config.lang == Lang::Pt;
    let state = app.app_update.lock().unwrap().clone();
    let mut check = false;
    let mut download = false;

    theme::card_frame().show(ui, |ui| {
        let w = ui.available_width();
        ui.set_min_width(w);
        ui.set_max_width(w);
        ui.label(
            egui::RichText::new(if pt { "Atualizações do app" } else { "App updates" })
                .color(theme::text_muted())
                .size(12.0)
                .family(theme::bold()),
        );
        ui.add_space(8.0);
        ui.label(format!("{} {}", if pt { "Versão instalada:" } else { "Installed version:" }, CURRENT_VERSION));
        ui.add_space(6.0);
        if ui
            .checkbox(
                &mut app.config.auto_check_updates,
                if pt { "Procurar atualizações ao abrir (1× por dia)" } else { "Check for updates on startup (once a day)" },
            )
            .changed()
        {
            *changed = true;
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(if pt {
                    "Só consulta a página pública de releases no GitHub — nenhum dado seu é enviado. O download é conferido por SHA-256 antes de instalar."
                } else {
                    "Only queries the public GitHub releases page — none of your data is sent. Downloads are checked with SHA-256 before installing."
                })
                .color(theme::text_faint())
                .size(12.0),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let busy = matches!(state, UpdateState::Checking | UpdateState::Downloading { .. });
            if ui
                .add_enabled(!busy, theme::ghost_button(if pt { "Verificar agora" } else { "Check now" }))
                .clicked()
            {
                check = true;
            }
            match &state {
                UpdateState::Idle => {}
                UpdateState::Checking => {
                    ui.add(egui::Spinner::new().color(theme::accent_text()));
                }
                UpdateState::UpToDate => {
                    ui.label(
                        egui::RichText::new(if pt { "\u{e184} Você está na versão mais recente" } else { "\u{e184} You're on the latest version" })
                            .color(theme::accent_text()),
                    );
                }
                UpdateState::Available(info) => {
                    if ui
                        .add(theme::accent_button(&if pt {
                            format!("Atualizar para {}", info.version)
                        } else {
                            format!("Update to {}", info.version)
                        }))
                        .clicked()
                    {
                        download = true;
                    }
                }
                UpdateState::Downloading { progress, .. } => {
                    ui.add(egui::ProgressBar::new(*progress).desired_width(160.0).show_percentage());
                }
                UpdateState::Ready { version, .. } => {
                    ui.label(
                        egui::RichText::new(if pt {
                            format!("Versão {version} pronta — use o aviso no topo para reiniciar.")
                        } else {
                            format!("Version {version} ready — use the banner at the top to restart.")
                        })
                        .color(theme::accent_text()),
                    );
                }
                UpdateState::Error(e) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{} {e}", if pt { "Falha:" } else { "Failed:" }))
                                .color(theme::danger()),
                        )
                        .wrap(),
                    );
                }
            }
        });
    });

    if check {
        // Verificação manual ignora "pular esta versão".
        app.config.skipped_version.clear();
        *changed = true;
        app.check_app_update();
    }
    if download {
        app.download_app_update();
    }
}
