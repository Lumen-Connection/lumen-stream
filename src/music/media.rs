//! Controles de mídia do sistema: teclas do teclado, fone e o painel do Windows
//! (SMTC) ou do Linux (MPRIS), com título, artista e capa.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use super::covers::{Art, read_art};

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekTo(u64),
    /// Avançar ou voltar, em milissegundos.
    SeekBy(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub path: String,
    pub duration_ms: u64,
}

enum Update {
    Track(NowPlaying),
    State { playing: bool, at_ms: u64 },
    Clear,
}

pub struct MediaKeys {
    tx: Sender<Update>,
    rx: Receiver<Key>,
}

impl MediaKeys {
    /// Uma thread própria fala com o sistema: publicar a capa espera o Windows ler
    /// o arquivo, e isso não pode segurar a interface.
    pub fn new(window: &impl HasWindowHandle, ctx: &egui::Context) -> Self {
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
            _ => None,
        };
        let (tx, updates) = channel();
        let (keys, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let config = PlatformConfig {
                display_name: brand!(),
                dbus_name: "volumen",
                hwnd: hwnd.map(|h| h as *mut std::ffi::c_void),
            };
            let controls = MediaControls::new(config).and_then(|mut c| {
                c.attach(move |e| {
                    if let Some(k) = translate(e) {
                        keys.send(k).ok();
                        ctx.request_repaint();
                    }
                })?;
                Ok(c)
            });
            match controls {
                Ok(c) => publish(c, updates),
                // Sem isto o app funciona igual, só não responde às teclas de mídia.
                Err(e) => crate::applog::error(&format!("controles de mídia: {e:?}")),
            }
        });
        MediaKeys { tx, rx }
    }

    pub fn next_key(&self) -> Option<Key> {
        self.rx.try_recv().ok()
    }

    pub fn set_track(&self, t: NowPlaying) {
        self.tx.send(Update::Track(t)).ok();
    }

    pub fn set_state(&self, playing: bool, at_ms: u64) {
        self.tx.send(Update::State { playing, at_ms }).ok();
    }

    pub fn clear(&self) {
        self.tx.send(Update::Clear).ok();
    }
}

fn translate(e: MediaControlEvent) -> Option<Key> {
    let signed = |dir: SeekDirection, d: Duration| {
        let ms = d.as_millis() as i64;
        Key::SeekBy(if dir == SeekDirection::Forward { ms } else { -ms })
    };
    Some(match e {
        MediaControlEvent::Play => Key::Play,
        MediaControlEvent::Pause => Key::Pause,
        MediaControlEvent::Toggle => Key::Toggle,
        MediaControlEvent::Next => Key::Next,
        MediaControlEvent::Previous => Key::Previous,
        MediaControlEvent::Stop => Key::Stop,
        MediaControlEvent::SetPosition(MediaPosition(p)) => Key::SeekTo(p.as_millis() as u64),
        MediaControlEvent::Seek(dir) => signed(dir, Duration::from_secs(10)),
        MediaControlEvent::SeekBy(dir, d) => signed(dir, d),
        _ => return None,
    })
}

fn publish(mut controls: MediaControls, updates: Receiver<Update>) {
    let cover = crate::paths::data_dir().join("now-playing.jpg");
    while let Ok(u) = updates.recv() {
        let r = match u {
            Update::Track(t) => {
                let url = write_cover(&t.path, &cover);
                controls.set_metadata(MediaMetadata {
                    title: Some(&t.title),
                    artist: Some(&t.artist),
                    album: Some(&t.album),
                    cover_url: url.as_deref(),
                    duration: (t.duration_ms > 0).then(|| Duration::from_millis(t.duration_ms)),
                })
            }
            Update::State { playing, at_ms } => {
                let progress = Some(MediaPosition(Duration::from_millis(at_ms)));
                controls.set_playback(if playing {
                    MediaPlayback::Playing { progress }
                } else {
                    MediaPlayback::Paused { progress }
                })
            }
            Update::Clear => controls.set_playback(MediaPlayback::Stopped),
        };
        if let Err(e) = r {
            crate::applog::error(&format!("controles de mídia: {e:?}"));
        }
    }
}

/// O painel do sistema só aceita capa por endereço, então ela vai para um arquivo.
fn write_cover(track: &str, to: &PathBuf) -> Option<String> {
    let bytes = read_art(&Art::Track(track.to_string()))?;
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(512, 512).to_rgb8();
    img.save(to).ok()?;
    Some(format!("file://{}", to.display()))
}
