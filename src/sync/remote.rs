//! O celular como controle remoto: ele lê o que toca aqui e manda comandos.
//!
//! O servidor corre em outras threads e não toca em nada: guarda o pedido, e a tela
//! o executa no quadro seguinte. O caminho de volta é igual, com o estado publicado.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::app::App;
use crate::music::playqueue::Repeat;

/// Quem parou de perguntar há mais que isto não está mais com o controle aberto.
const LISTENING: Duration = Duration::from_secs(10);
/// Estado mais velho que isto não serve: espera-se um novo.
const FRESH: Duration = Duration::from_millis(700);
/// Pedidos acumulados com a tela travada: os mais velhos não interessam.
const MAX_PENDING: usize = 32;
const QUEUE_SHOWN: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Toggle,
    Next,
    Previous,
    Seek(u64),
    Volume(f32),
    Shuffle(bool),
    Repeat(i64),
    Like(i64),
    /// A enésima da fila mostrada.
    Jump(usize),
    Play(i64, Option<i64>),
    Enqueue(i64),
}

#[derive(Default)]
pub struct Remote {
    pub on: AtomicBool,
    state: Mutex<Option<(Instant, Value)>>,
    asked: Mutex<Option<Instant>>,
    pending: Mutex<VecDeque<Cmd>>,
}

pub fn parse(v: &Value) -> Option<Cmd> {
    let int = |k: &str| v[k].as_i64();
    Some(match v["cmd"].as_str()? {
        "toggle" => Cmd::Toggle,
        "next" => Cmd::Next,
        "previous" => Cmd::Previous,
        "seek" => Cmd::Seek(int("positionMs")?.max(0) as u64),
        "volume" => Cmd::Volume(v["volume"].as_f64().filter(|x| x.is_finite())?.clamp(0.0, 1.0) as f32),
        "shuffle" => Cmd::Shuffle(v["on"].as_bool()?),
        "repeat" => Cmd::Repeat(int("mode")?),
        "like" => Cmd::Like(int("trackId")?),
        "jump" => Cmd::Jump(usize::try_from(int("index")?).ok()?),
        "play" => Cmd::Play(int("trackId")?, int("playlistId")),
        "enqueue" => Cmd::Enqueue(int("trackId")?),
        _ => return None,
    })
}

impl Remote {
    pub fn push(&self, c: Cmd) {
        let mut q = self.pending.lock().unwrap();
        // Arrastar o volume manda dezenas: só o último importa.
        if let (Some(Cmd::Volume(_)), Cmd::Volume(_)) | (Some(Cmd::Seek(_)), Cmd::Seek(_)) = (q.back(), &c) {
            q.pop_back();
        }
        q.push_back(c);
        while q.len() > MAX_PENDING {
            q.pop_front();
        }
    }

    /// O estado de agora. Se o guardado envelheceu, acorda a tela e espera um pouco.
    pub fn read(&self, wake: impl Fn()) -> Option<Value> {
        *self.asked.lock().unwrap() = Some(Instant::now());
        let get = || self.state.lock().unwrap().clone();
        let mut now = get();
        if now.as_ref().is_none_or(|(at, _)| at.elapsed() > FRESH) {
            wake();
            for _ in 0..25 {
                std::thread::sleep(Duration::from_millis(20));
                now = get();
                if now.as_ref().is_some_and(|(at, _)| at.elapsed() < FRESH) {
                    break;
                }
            }
        }
        let (at, mut v) = now?;
        v["ageMs"] = json!(at.elapsed().as_millis() as u64);
        Some(v)
    }

    fn wanted(&self) -> bool {
        self.asked.lock().unwrap().is_some_and(|t| t.elapsed() < LISTENING)
    }
}

/// Na tela, a cada quadro: executa o que pediram e publica como ficou.
pub fn tick(app: &mut App) {
    let Some(remote) = app.sync.as_ref().map(|s| s.remote()) else { return };
    remote.on.store(app.config.remote_control, Ordering::Relaxed);
    let todo = std::mem::take(&mut *remote.pending.lock().unwrap());
    if app.config.remote_control {
        for c in todo {
            run(app, c);
        }
    }
    if remote.wanted() {
        *remote.state.lock().unwrap() = Some((Instant::now(), state(app)));
    }
}

pub fn run(app: &mut App, c: Cmd) {
    let m = &mut app.music;
    match c {
        Cmd::Toggle => m.toggle(),
        Cmd::Next => m.next(),
        Cmd::Previous => m.prev(),
        Cmd::Seek(ms) => m.seek(ms),
        Cmd::Volume(v) => m.set_volume(v),
        Cmd::Shuffle(on) => {
            m.queue.set_shuffle(on);
            m.save();
        }
        Cmd::Repeat(n) => {
            m.queue.repeat = match n {
                1 => Repeat::All,
                2 => Repeat::One,
                _ => Repeat::Off,
            };
            m.save();
        }
        Cmd::Like(id) => m.toggle_like(id),
        Cmd::Jump(n) => {
            let user = m.queue.user.len();
            if n < user { m.jump_user(n) } else { m.jump_upcoming(n - user) }
        }
        Cmd::Play(id, playlist) if m.track(id).is_some() => {
            let list = playlist.map(|p| m.playlist_ids(p).to_vec()).filter(|l| l.contains(&id));
            let name = playlist.and_then(|p| m.playlist(p)).map(|p| p.name.clone());
            let all = || m.tracks.iter().map(|t| t.id).collect();
            let (ids, name) = match (list, name) {
                (Some(l), Some(n)) => (l, n),
                _ => (all(), "Biblioteca".to_string()),
            };
            m.play(id, ids, &name);
        }
        Cmd::Enqueue(id) if m.track(id).is_some() => m.enqueue(&[id], false),
        Cmd::Play(..) | Cmd::Enqueue(_) => {}
    }
}

pub fn state(app: &App) -> Value {
    let m = &app.music;
    let song = |id: i64| {
        let t = m.track(id)?;
        Some(json!({
            "trackId": id, "title": t.title, "artist": t.artist, "album": t.album,
            "liked": t.liked, "coverColor1": t.color1, "coverColor2": t.color2,
        }))
    };
    let next: Vec<Value> =
        m.queue.user.iter().copied().chain(m.queue.upcoming()).take(QUEUE_SHOWN).filter_map(song).collect();
    json!({
        "current": m.queue.current.and_then(song),
        "playing": m.is_playing(),
        "positionMs": m.position_ms(),
        "durationMs": m.duration_ms(),
        "volume": m.volume(),
        "shuffle": m.queue.shuffle,
        "repeat": match m.queue.repeat { Repeat::Off => 0, Repeat::All => 1, Repeat::One => 2 },
        "contextName": m.queue.context_name,
        "next": next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_commands_with_their_values_are_accepted() {
        assert_eq!(parse(&json!({"cmd":"seek","positionMs":-5})), Some(Cmd::Seek(0)));
        assert_eq!(parse(&json!({"cmd":"volume","volume":7})), Some(Cmd::Volume(1.0)));
        assert_eq!(parse(&json!({"cmd":"play","trackId":3})), Some(Cmd::Play(3, None)));
        assert_eq!(parse(&json!({"cmd":"jump","index":-1})), None);
        assert_eq!(parse(&json!({"cmd":"apagar"})), None);
        assert_eq!(parse(&json!([])), None);
    }

    #[test]
    fn dragging_keeps_the_last_value_and_the_line_never_grows_forever() {
        let r = Remote::default();
        for i in 0..50 {
            r.push(Cmd::Volume(i as f32 / 50.0));
        }
        assert_eq!(*r.pending.lock().unwrap(), [Cmd::Volume(0.98)]);
        for _ in 0..100 {
            r.push(Cmd::Next);
        }
        assert_eq!(r.pending.lock().unwrap().len(), MAX_PENDING);
        assert!(r.read(|| {}).is_none(), "a tela nunca publicou");
    }
}
