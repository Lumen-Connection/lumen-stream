#![windows_subsystem = "windows"]

/// Nome que a pessoa lê. Trocar aqui troca no app inteiro.
///
/// É macro, e não `const`, para caber em `concat!`. Os identificadores em disco e
/// na rede (pasta de dados, exe, repositório) seguem os nomes antigos de propósito:
/// mudar qualquer um deles perderia dados ou quebraria a atualização.
macro_rules! brand {
    () => {
        "Volumen"
    };
}

mod app;
mod applog;
mod backup;
mod config;
mod db;
mod download;
mod games;
mod music;
mod notify;
mod paths;
mod queue;
mod sync;
mod tray;
mod ui;
mod updater;

fn main() -> eframe::Result<()> {
    if tray::call_hidden(&paths::data_dir()) {
        return Ok(());
    }
    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
    let _enter = rt.enter();

    applog::info(concat!(brand!(), " iniciado"));
    updater::cleanup_leftovers();
    if let Some(done) = backup::apply_pending(&paths::data_dir()) {
        match done {
            Ok(()) => applog::info("backup restaurado"),
            Err(e) => applog::error(&format!("restauração do backup: {e}")),
        }
    }
    let cfg = config::settings::Config::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([cfg.win_w, cfg.win_h])
        .with_min_inner_size([700.0, 450.0])
        .with_title(brand!())
        // A moldura é do app (`ui::titlebar`), para acompanhar o tema.
        .with_decorations(false)
        .with_maximized(cfg.maximized);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        brand!(),
        options,
        Box::new(|cc| {
            Ok(Box::new(app::App::new(&cc.egui_ctx)) as Box<dyn eframe::App>)
        }),
    )
}

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/brand/icone-1024.png");
    let icon = image::load_from_memory(bytes).ok()?.thumbnail(256, 256).to_rgba8();
    let (iw, ih) = icon.dimensions();
    Some(egui::IconData {
        rgba: icon.into_raw(),
        width: iw,
        height: ih,
    })
}
