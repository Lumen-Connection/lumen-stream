//! Tocar com a janela fechada: o ícone na bandeja e o aviso a quem abrir o app de novo.
//!
//! O ícone só existe enquanto a janela está escondida. Quem abre o app nesse meio
//! tempo não ganha uma segunda cópia: ela pede à primeira que apareça e sai.

use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fs2::FileExt;

const LOCK: &str = "bandeja.lock";
const CALL: &str = "bandeja.abrir";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Show,
    Toggle,
    Next,
    Previous,
    Quit,
}

type Acts = Arc<Mutex<Vec<Act>>>;

/// Há um app escondido na bandeja? Então ele é chamado, e este pode sair.
pub fn call_hidden(data: &Path) -> bool {
    let Ok(file) = File::options().write(true).open(data.join(LOCK)) else { return false };
    let busy = file.try_lock_exclusive().is_err();
    busy && std::fs::write(data.join(CALL), b"").is_ok()
}

/// Segura a vaga de "escondido" e escuta quem chamar.
struct Watch {
    _lock: File,
    alive: Arc<AtomicBool>,
}

impl Watch {
    fn new(data: &Path, on_call: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let lock = File::options().write(true).create(true).truncate(false).open(data.join(LOCK))?;
        lock.try_lock_exclusive()?;
        let call = data.join(CALL);
        let _ = std::fs::remove_file(&call);
        let alive = Arc::new(AtomicBool::new(true));
        let on = alive.clone();
        std::thread::spawn(move || {
            while on.load(Ordering::Relaxed) {
                if call.exists() && std::fs::remove_file(&call).is_ok() {
                    on_call();
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        });
        Ok(Watch { _lock: lock, alive })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}

/// O que a bandeja mostra.
#[derive(Clone, Default, PartialEq)]
pub struct Shown {
    pub title: String,
    pub playing: bool,
}

pub struct Tray {
    icon: icon::Icon,
    _watch: Watch,
    acts: Acts,
    shown: Shown,
    pt: bool,
}

impl Tray {
    /// Falha onde não há bandeja: aí a janela fecha como sempre.
    pub fn new(ctx: &egui::Context, data: &Path, pt: bool) -> Result<Self, String> {
        let acts = Acts::default();
        let icon = icon::Icon::new(ctx, &acts, pt)?;
        let (list, wake) = (acts.clone(), ctx.clone());
        let watch = Watch::new(data, move || {
            list.lock().unwrap().push(Act::Show);
            wake.request_repaint();
        })
        .map_err(|e| e.to_string())?;
        Ok(Tray { icon, _watch: watch, acts, shown: Shown::default(), pt })
    }

    pub fn take(&self) -> Vec<Act> {
        std::mem::take(&mut self.acts.lock().unwrap())
    }

    pub fn show(&mut self, now: Shown) {
        if now != self.shown {
            self.icon.update(&now, self.pt);
            self.shown = now;
        }
    }
}

#[cfg(windows)]
mod icon {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::{Act, Acts, Shown};

    pub const AVAILABLE: bool = true;

    pub struct Icon {
        tray: TrayIcon,
        toggle: MenuItem,
    }

    fn label(playing: bool, pt: bool) -> &'static str {
        match (playing, pt) {
            (true, true) => "Pausar",
            (true, false) => "Pause",
            (false, true) => "Tocar",
            (false, false) => "Play",
        }
    }

    impl Icon {
        pub fn new(ctx: &egui::Context, acts: &Acts, pt: bool) -> Result<Self, String> {
            let t = |p, e| if pt { p } else { e };
            let item = |id: &str, text: &str| MenuItem::with_id(id, text, true, None);
            let toggle = item("tocar", label(false, pt));
            let menu = Menu::with_items(&[
                &item("abrir", t(concat!("Abrir o ", brand!()), concat!("Open ", brand!()))),
                &PredefinedMenuItem::separator(),
                &toggle,
                &item("proxima", t("Próxima", "Next")),
                &item("anterior", t("Anterior", "Previous")),
                &PredefinedMenuItem::separator(),
                &item("sair", t("Sair", "Quit")),
            ])
            .map_err(|e| e.to_string())?;
            let image = image::load_from_memory(include_bytes!("../assets/brand/icone-1024.png")).map_err(|e| e.to_string())?;
            let image = image.thumbnail(32, 32).to_rgba8();
            let (w, h) = image.dimensions();
            let image = tray_icon::Icon::from_rgba(image.into_raw(), w, h).map_err(|e| e.to_string())?;
            let tray = TrayIconBuilder::new()
                .with_icon(image)
                .with_tooltip(brand!())
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|e| e.to_string())?;

            let send = |acts: &Acts, ctx: &egui::Context| {
                let (acts, ctx) = (acts.clone(), ctx.clone());
                move |a: Act| {
                    acts.lock().unwrap().push(a);
                    ctx.request_repaint();
                }
            };
            let from_menu = send(acts, ctx);
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                from_menu(match e.id.0.as_str() {
                    "abrir" => Act::Show,
                    "tocar" => Act::Toggle,
                    "proxima" => Act::Next,
                    "anterior" => Act::Previous,
                    "sair" => Act::Quit,
                    _ => return,
                });
            })));
            let from_icon = send(acts, ctx);
            TrayIconEvent::set_event_handler(Some(move |e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    from_icon(Act::Show);
                }
            }));
            Ok(Icon { tray, toggle })
        }

        pub fn update(&mut self, now: &Shown, pt: bool) {
            self.toggle.set_text(label(now.playing, pt));
            // O Windows corta a dica em 127 caracteres.
            let tip: String = if now.title.is_empty() { brand!().into() } else { now.title.chars().take(110).collect() };
            let _ = self.tray.set_tooltip(Some(tip));
        }
    }
}

#[cfg(not(windows))]
mod icon {
    use super::{Acts, Shown};

    pub const AVAILABLE: bool = false;
    pub struct Icon;

    impl Icon {
        pub fn new(_: &egui::Context, _: &Acts, _: bool) -> Result<Self, String> {
            Err("sem bandeja neste sistema".into())
        }
        pub fn update(&mut self, _: &Shown, _: bool) {}
    }
}

pub use icon::AVAILABLE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_calls_the_hidden_one_only_while_it_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!call_hidden(dir.path()), "ninguém escondido");
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        let w = Watch::new(dir.path(), move || flag.store(true, Ordering::Relaxed)).unwrap();
        assert!(call_hidden(dir.path()));
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            if called.load(Ordering::Relaxed) {
                break;
            }
        }
        assert!(called.load(Ordering::Relaxed), "a escondida foi chamada");
        drop(w);
        assert!(!call_hidden(dir.path()), "com a janela de volta, abrir de novo é abrir de novo");
    }
}
