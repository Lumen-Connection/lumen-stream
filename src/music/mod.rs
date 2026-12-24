//! Música: o que era o Lumen Music, dentro do Volumen.
//!
//! `Music` junta as peças (biblioteca, fila, player, capas) e é a única coisa que
//! as telas usam. Todo trabalho pesado roda em threads com conexão própria ao
//! banco; a tela relê quando `library::epoch` muda.

pub mod albums;
pub mod analysis;
pub mod artists;
pub mod clip;
pub mod clip_search;
pub mod covers;
pub mod facts;
pub mod history;
pub mod import;
pub mod jobs;
pub mod legacy;
pub mod library;
pub mod lrc;
pub mod media;
pub mod mix;
pub mod online;
pub mod player;
pub mod loudness;
pub mod m3u;
pub mod radio;
pub mod repair;
pub mod rules;
pub mod titles;
pub mod sound;
pub mod playqueue;
pub mod scan;
pub mod smart;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clip::Clip;
use covers::{Art, Covers};
use history::Listening;
use library::{Library, Playlist, SavedPlayback, Track};
use media::{Key, MediaKeys, NowPlaying};
use player::{Event, Player};
use playqueue::{PlayQueue, Repeat};
use scan::LyricLine;

const SAVE_EVERY: Duration = Duration::from_secs(10);
/// Uma escuta conta depois de 30 s, ou na metade em músicas curtas.
const COUNTS_AFTER_MS: u64 = 30_000;
/// Quanto antes do fim a próxima é entregue ao player. Cedo demais seguraria o
/// arquivo aberto (atrapalha editar e apagar); tarde demais, ela não emenda.
const PREPARE_AHEAD_MS: u64 = 10_000;
/// Erros seguidos antes de desistir: com o HD externo desligado, sem isto o app
/// passaria a lista inteira num piscar.
const MAX_FAILURES: u32 = 4;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ScanState {
    #[default]
    Idle,
    Running {
        done: usize,
        total: usize,
    },
    Done(scan::ScanResult),
}

/// Clipe tocando no lugar da música.
struct Showing {
    track: i64,
    clip: Clip,
    /// Mesma gravação: música e clipe dividem o ponto.
    synced: bool,
    /// Onde a música parou, quando não dividem.
    back_ms: u64,
}

pub enum Notice {
    Playback { title: String, error: String },
    GaveUp,
    Imported(legacy::Imported),
    ImportFailed(String),
}

/// A letra de uma música, pronta para mostrar.
#[derive(Debug, Default, PartialEq)]
pub struct Sheet {
    pub lines: Vec<LyricLine>,
    /// Um verso traduzido por linha, ou nada se não há tradução.
    pub translation: Vec<String>,
    /// Veio do LRCLIB, e não do arquivo.
    pub from_net: bool,
}

pub struct Music {
    pub lib: Library,
    db_path: PathBuf,
    player: Option<Player>,
    pub queue: PlayQueue,
    pub covers: Covers,
    media: Option<MediaKeys>,

    pub tracks: Vec<Track>,
    index: HashMap<i64, usize>,
    pub playlists: Vec<Playlist>,
    members: HashMap<i64, Vec<i64>>,
    pub artists: artists::Index,
    pub albums: albums::Index,
    pub artist_rules: artists::Rules,
    pub artist_images: HashMap<String, String>,
    /// Playlists que acompanham um link, e o link.
    pub links: HashMap<i64, String>,
    /// Playlists por regras e o que há em cada uma agora.
    pub rule_lists: Vec<rules::RulePlaylist>,
    rule_ids: HashMap<i64, Vec<i64>>,
    epoch: u64,
    /// A leitura dos arquivos antigos já foi disparada nesta sessão.
    read_started: bool,

    volume: f32,
    muted: bool,
    sound: sound::Live,
    /// Sessão anterior restaurada, ainda sem som: só carrega ao dar play.
    resume_at: Option<u64>,
    counted: bool,
    /// Escuta em andamento, para o histórico.
    listening: Option<Listening>,
    /// A próxima que o player já tem, e como passar para ela.
    prepared: Option<(i64, mix::Transition)>,
    /// O que se mediu de cada música.
    pub facts: mix::FactsMap,
    pub folders: Vec<library::Folder>,
    /// "Sua semana", com a segunda-feira em que foi feita.
    pub week: Vec<i64>,
    pub jobs: jobs::Jobs,
    /// Medir sozinho o que for novo.
    pub measure_new: bool,
    looked_at: usize,
    /// Quantas faltavam medir na última vez que se tentou.
    tried: usize,
    /// O aleatório evita o que tocou há pouco e o mesmo artista em seguida.
    fresh_shuffle: bool,
    lyric_index: Arc<Mutex<Arc<facts::LyricIndex>>>,
    lyric_epoch: u64,
    failures: u32,
    saved_at: Instant,
    pub sleep_at: Option<Instant>,
    /// Parar quando a música de agora acabar.
    pub sleep_after_track: bool,
    device: Option<String>,
    showing: Option<Showing>,
    /// Clipe de cada música que tem um.
    clips: HashMap<i64, Clip>,
    kept_clips: std::collections::HashSet<i64>,

    pub scan: Arc<Mutex<ScanState>>,
    ingesting: Arc<AtomicBool>,
    ingest_epoch: u64,
    pub import: import::Shared,
    lyrics: Option<(i64, Arc<Mutex<Option<Arc<Sheet>>>>)>,
    notices: Arc<Mutex<Vec<Notice>>>,
}

impl Music {
    pub fn new(db_path: PathBuf, ctx: &egui::Context) -> Result<Self, String> {
        let lib = Library::open(&db_path).map_err(|e| e.to_string())?;
        let notices: Arc<Mutex<Vec<Notice>>> = Arc::default();
        // Antes de qualquer outra coisa entrar na biblioteca: vazia, ela mantém os
        // ids antigos e o celular pareado continua valendo.
        if lib.meta(legacy::DONE_KEY).is_none() {
            if let Some(old) = legacy::default_path() {
                match legacy::import(&old, &lib) {
                    Ok(n) => {
                        crate::applog::info(&format!("Lumen Music importado: {n:?}"));
                        if n.tracks + n.playlists > 0 {
                            notices.lock().unwrap().push(Notice::Imported(n));
                        }
                        lib.set_meta(legacy::DONE_KEY, "1");
                    }
                    Err(e) => {
                        crate::applog::error(&format!("importação do Lumen Music: {e}"));
                        notices.lock().unwrap().push(Notice::ImportFailed(e));
                    }
                }
            }
        }

        let saved = lib.load_playback();
        let mut seed = [0u8; 8];
        getrandom::fill(&mut seed).ok();
        let mut queue = PlayQueue::new(u64::from_le_bytes(seed));
        queue.shuffle = saved.shuffle;
        queue.repeat = Repeat::from_u8(saved.repeat);
        queue.restore(
            saved.track,
            saved.context,
            saved.context_index,
            &saved.context_name,
            saved.user_queue,
        );
        let mut m = Music {
            lib,
            db_path,
            player: None,
            queue,
            covers: Covers::new(ctx),
            media: None,
            tracks: Vec::new(),
            index: HashMap::new(),
            playlists: Vec::new(),
            members: HashMap::new(),
            artists: Default::default(),
            albums: Default::default(),
            artist_rules: Default::default(),
            artist_images: HashMap::new(),
            links: HashMap::new(),
            rule_lists: Vec::new(),
            rule_ids: HashMap::new(),
            epoch: 0,
            read_started: false,
            volume: saved.volume.clamp(0.0, 1.0),
            muted: saved.muted,
            sound: sound::Live::default(),
            resume_at: saved.track.map(|_| saved.position_ms.max(0) as u64),
            counted: true,
            listening: None,
            prepared: None,
            facts: HashMap::new(),
            folders: Vec::new(),
            week: Vec::new(),
            jobs: Default::default(),
            measure_new: false,
            looked_at: 0,
            tried: 0,
            fresh_shuffle: true,
            lyric_index: Arc::default(),
            lyric_epoch: 0,
            failures: 0,
            saved_at: Instant::now(),
            sleep_at: None,
            sleep_after_track: false,
            device: None,
            showing: None,
            clips: HashMap::new(),
            kept_clips: Default::default(),
            scan: Arc::default(),
            ingesting: Arc::default(),
            ingest_epoch: u64::MAX,
            import: Arc::default(),
            lyrics: None,
            notices,
        };
        m.reload();
        Ok(m)
    }

    // ------------------------------------------------------------ consulta

    pub fn track(&self, id: i64) -> Option<&Track> {
        self.index.get(&id).map(|i| &self.tracks[*i])
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn by_path(&self, path: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.path == path)
    }

    pub fn current(&self) -> Option<&Track> {
        self.track(self.queue.current?)
    }

    pub fn playlist(&self, id: i64) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn rule_ids(&self, id: i64) -> &[i64] {
        self.rule_ids.get(&id).map_or(&[], |v| v)
    }

    /// Toca uma música e, depois dela, as parecidas que há na biblioteca.
    pub fn play_radio(&mut self, id: i64, name: &str) -> usize {
        let Some(seed) = self.track(id).cloned() else { return 0 };
        let list = radio::build(&seed, &self.tracks, &self.artists, &self.members, library::now_ms());
        let n = list.len() - 1;
        // A ordem da rádio já é a escolhida: embaralhar a desfaria.
        self.queue.set_shuffle(false);
        if self.queue.current == Some(id) && self.is_playing() {
            self.queue.play(id, list, name);
            self.save();
        } else {
            self.play_all(list, name);
        }
        n
    }

    pub fn playlist_ids(&self, id: i64) -> &[i64] {
        self.members.get(&id).map_or(&[], |v| v)
    }

    pub fn is_playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn position_ms(&self) -> u64 {
        let pos = match (self.resume_at, &self.player) {
            (Some(ms), _) => ms,
            (None, Some(p)) => p.position_ms(),
            _ => 0,
        };
        // A duração da tag pode errar por alguns milissegundos para menos.
        match self.duration_ms() {
            0 => pos,
            d => pos.min(d),
        }
    }

    pub fn duration_ms(&self) -> u64 {
        if let Some(s) = &self.showing {
            return s.clip.duration_ms;
        }
        self.current().map_or(0, |t| t.duration_ms.max(0) as u64)
    }

    /// Clipe tocando agora.
    pub fn clip(&self) -> Option<&Clip> {
        self.showing.as_ref().map(|s| &s.clip)
    }

    /// Clipe já escolhido para a música atual.
    pub fn known_clip(&self) -> Option<&Clip> {
        self.clips.get(&self.queue.current?)
    }

    /// Posição na música, que é o que a letra segue e o que a sessão guarda.
    /// `None` num clipe de outra duração, onde os tempos não se correspondem.
    pub fn song_position_ms(&self) -> Option<u64> {
        self.showing.as_ref().is_none_or(|s| s.synced).then(|| self.position_ms())
    }

    pub fn can_play(&self) -> bool {
        self.player.is_some()
    }

    /// Relê a letra na próxima vez: uma transcrição pode ter acabado de criá-la.
    pub fn forget_lyrics(&mut self) {
        self.lyrics = None;
    }

    /// Letra da música atual: `None` enquanto lê, sem linhas se não há.
    pub fn sheet(&mut self) -> Option<Arc<Sheet>> {
        let t = self.current()?;
        let (id, path) = (t.id, t.path.clone());
        if self.lyrics.as_ref().is_none_or(|(have, _)| *have != id) {
            let slot: Arc<Mutex<Option<Arc<Sheet>>>> = Arc::default();
            let (out, db) = (slot.clone(), self.db_path.clone());
            std::thread::spawn(move || {
                let own = scan::read_lyrics(Path::new(&path));
                let kept = Library::open(&db).map(|lib| {
                    // A busca por trecho acompanha o que mudou no arquivo.
                    if own.is_some() || Path::new(&path).is_file() {
                        lib.keep_file_lyrics(id, own.as_deref());
                    }
                    lib.stored_lyrics(id)
                });
                let kept = kept.unwrap_or_default();
                let from_net = own.is_none() && kept.origin == "net";
                let lines = scan::parse_lyrics(&own.unwrap_or(kept.body));
                let translation = match kept.translation.is_empty() || lines.is_empty() {
                    true => Vec::new(),
                    false => facts::align_translation(&lines, &kept.translation),
                };
                *out.lock().unwrap() = Some(Arc::new(Sheet { lines, translation, from_net }));
            });
            self.lyrics = Some((id, slot));
        }
        self.lyrics.as_ref()?.1.lock().unwrap().clone()
    }

    pub fn lyrics(&mut self) -> Option<Vec<LyricLine>> {
        self.sheet().map(|s| s.lines.clone())
    }

    /// Letras em que se canta o trecho.
    pub fn find_in_lyrics(&self, query: &str, max: usize) -> Vec<(i64, LyricLine)> {
        let index = self.lyric_index.lock().unwrap().clone();
        index.find(query, max)
    }

    /// Quem tem letra, no arquivo ou guardada.
    pub fn with_lyrics(&self) -> std::collections::HashSet<i64> {
        self.lyric_index.lock().unwrap().ids()
    }

    /// Liga ou desliga a medida do som.
    pub fn measure(&mut self, on: bool) {
        self.measure_new = on;
        self.tried = 0;
        if !on {
            self.jobs.sound.stop();
        }
    }

    /// Refaz o índice das letras quando alguma muda.
    fn index_lyrics(&mut self) {
        let now = facts::lyrics_epoch();
        if self.lyric_epoch == now {
            return;
        }
        self.lyric_epoch = now;
        let (db, out) = (self.db_path.clone(), self.lyric_index.clone());
        std::thread::spawn(move || {
            if let Ok(lib) = Library::open(&db) {
                let index = Arc::new(facts::LyricIndex::build(lib.all_lyrics()));
                *out.lock().unwrap() = index;
            }
        });
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.lock().unwrap())
    }

    // ---------------------------------------------------------- reprodução

    /// Toca `track` e continua pela lista de onde ela saiu. Clicar na que já está
    /// tocando alterna pausa.
    pub fn play(&mut self, track: i64, context: Vec<i64>, name: &str) {
        if self.queue.current == Some(track) {
            let at = self.queue.context == context;
            if !at {
                self.queue.play(track, context, name);
            }
            return self.toggle();
        }
        self.queue.play(track, context, name);
        self.failures = 0;
        self.load_current(0);
    }

    pub fn play_all(&mut self, context: Vec<i64>, name: &str) {
        if self.queue.play_all(context, name).is_some() {
            self.failures = 0;
            self.load_current(0);
        }
    }

    pub fn shuffle_all(&mut self, context: Vec<i64>, name: &str) {
        self.queue.shuffle = true;
        self.play_all(context, name);
    }

    pub fn toggle(&mut self) {
        if self.is_playing() { self.pause() } else { self.resume() }
    }

    pub fn resume(&mut self) {
        if self.queue.current.is_none() {
            let all: Vec<i64> = self.tracks.iter().filter(|t| !t.missing).map(|t| t.id).collect();
            return self.play_all(all, "");
        }
        match (self.resume_at.take(), &self.player) {
            (Some(ms), _) => self.load_current(ms),
            (None, Some(p)) => {
                p.play();
                self.publish_state();
            }
            _ => {}
        }
    }

    pub fn pause(&mut self) {
        if let Some(p) = &self.player {
            p.pause();
        }
        self.publish_state();
        self.save();
    }

    pub fn next(&mut self) {
        if self.queue.next(false).is_some() {
            self.load_current(0);
        }
    }

    pub fn prev(&mut self) {
        // Passados 3 s, "anterior" volta ao começo da própria música.
        if self.position_ms() > 3000 || self.queue.prev().is_none() {
            self.seek(0);
        } else {
            self.load_current(0);
        }
    }

    pub fn seek(&mut self, ms: u64) {
        if self.resume_at.is_some() {
            self.resume_at = Some(ms);
        } else if let Some(p) = &self.player {
            p.seek(ms);
        }
        self.publish_state();
    }

    pub fn jump_upcoming(&mut self, n: usize) {
        if self.queue.jump_upcoming(n).is_some() {
            self.load_current(0);
        }
    }

    pub fn jump_user(&mut self, n: usize) {
        if n < self.queue.user.len() {
            let t = self.queue.user.remove(n);
            self.queue.current = Some(t);
            self.load_current(0);
        }
    }

    pub fn enqueue(&mut self, ids: &[i64], next: bool) {
        if next { self.queue.enqueue_next(ids) } else { self.queue.enqueue(ids) }
        if self.queue.current.is_none() {
            self.next();
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        self.muted = false;
        self.apply_volume();
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.apply_volume();
    }

    /// Equalizador e normalização escolhidos nas configurações.
    /// Troca a saída de som sem parar a música. `None` = a padrão do sistema.
    pub fn set_device(&mut self, id: Option<String>) {
        self.device = id.clone();
        if let Some(p) = &self.player {
            p.set_device(id);
        }
    }

    pub fn set_sound(&mut self, live: sound::Live) {
        self.sound = live;
        if let Some(p) = &self.player {
            p.set_sound(live);
        }
        self.prepare_next();
    }

    /// Mede a próxima antes da vez dela, para começar já no volume certo.
    fn prepare_next(&self) {
        let Some(p) = &self.player else { return };
        if self.sound.level.is_none() {
            return;
        }
        if let Some(t) = self.queue.peek().and_then(|id| self.track(id)) {
            p.prepare(Path::new(&t.path));
        }
    }

    fn apply_volume(&self) {
        if let Some(p) = &self.player {
            p.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    pub fn toggle_like(&mut self, id: i64) {
        if let Some(t) = self.track(id) {
            self.lib.set_liked(id, !t.liked);
        }
    }

    /// Guarda qual é o clipe da música.
    pub fn link_clip(&mut self, track: i64, clip: Clip) {
        if self.clips.get(&track) != Some(&clip) {
            self.lib.set_clip(track, &clip);
            self.clips.insert(track, clip);
        }
    }

    /// Desfaz a ligação da música atual com o clipe. O arquivo só vai para a Lixeira
    /// se foi o app que baixou e nenhuma outra música o usa.
    pub fn forget_clip(&mut self) {
        let Some(id) = self.queue.current else { return };
        if self.showing.as_ref().is_some_and(|s| s.track == id) {
            self.hide_clip();
        }
        let Some(c) = self.clips.remove(&id) else { return };
        self.lib.remove_clip(id);
        if !self.clips.values().any(|o| o.path == c.path) {
            clip_search::trash(vec![c.path]);
        }
    }

    /// Se o clipe da música atual fica fora da limpeza por espaço.
    pub fn clip_kept(&self) -> bool {
        self.queue.current.is_some_and(|id| self.kept_clips.contains(&id))
    }

    pub fn keep_clip(&mut self, keep: bool) {
        let Some(id) = self.queue.current else { return };
        self.lib.keep_clip(id, keep);
        if keep { self.kept_clips.insert(id) } else { self.kept_clips.remove(&id) };
    }

    /// Faz os clipes baixados caberem em `limit` bytes, tirando os vistos há mais
    /// tempo. `fresh` acabou de chegar e, como o que está tocando, não sai.
    /// Devolve quantos foram para a Lixeira.
    pub fn trim_clips(&mut self, limit: u64, fresh: &Path) -> usize {
        let uses = self.lib.clip_uses();
        let playing = self.clip().map(|c| c.path.clone());
        let stored = clip_search::files().into_iter().filter_map(|path| {
            let bytes = path.metadata().ok()?.len();
            let mine = || uses.iter().filter(|u| u.1 == path);
            let seen_at = mine().map(|u| u.2).max().unwrap_or(0);
            let keep = mine().any(|u| u.3) || path == fresh || playing.as_ref() == Some(&path);
            Some(clip_search::Stored { bytes, seen_at, keep, path })
        });
        let out = clip_search::excess(stored.collect(), limit);
        for (id, ..) in uses.iter().filter(|u| out.contains(&u.1)) {
            self.lib.remove_clip(*id);
            self.clips.remove(id);
        }
        let n = out.len();
        clip_search::trash(out);
        n
    }

    /// Apaga tudo que o app baixou de clipes. Vídeos do computador ficam.
    pub fn forget_downloaded_clips(&mut self) {
        if self.clip().is_some_and(|c| clip_search::is_ours(&c.path)) {
            self.hide_clip();
        }
        let ours: Vec<i64> =
            self.clips.iter().filter(|(_, c)| clip_search::is_ours(&c.path)).map(|(id, _)| *id).collect();
        for id in ours {
            self.lib.remove_clip(id);
            self.clips.remove(&id);
        }
        clip_search::trash(clip_search::files());
    }

    /// Troca a música pelo clipe dela, com o som do próprio clipe.
    pub fn show_clip(&mut self, clip: Clip) {
        self.hide_clip();
        let Some(t) = self.current() else { return };
        let (track, synced) = (t.id, clip.matches(t.duration_ms.max(0) as u64));
        let back_ms = self.position_ms();
        self.link_clip(track, clip.clone());
        self.lib.clip_seen(track);
        self.swap_source(if synced { back_ms } else { 0 }, |m| {
            m.showing = Some(Showing { track, clip, synced, back_ms });
        });
    }

    /// Volta à música: do mesmo ponto, ou de onde ela tinha parado.
    pub fn hide_clip(&mut self) {
        let Some(s) = &self.showing else { return };
        let at = if s.synced { self.position_ms() } else { s.back_ms };
        self.swap_source(at, |m| m.showing = None);
    }

    /// Muda o arquivo que toca sem mudar se está tocando nem contar outra escuta.
    fn swap_source(&mut self, at: u64, change: impl FnOnce(&mut Self)) {
        let (playing, counted) = (self.is_playing(), self.counted);
        change(self);
        if playing {
            self.load_current(at);
            self.counted = counted;
        } else {
            if let Some(p) = &self.player {
                p.stop();
            }
            self.prepared = None;
            self.resume_at = Some(at);
            self.publish_state();
        }
    }

    fn load_current(&mut self, from_ms: u64) {
        let Some(t) = self.current().cloned() else { return };
        if self.showing.as_ref().is_some_and(|s| s.track != t.id) {
            self.showing = None;
        }
        let Some(p) = &self.player else {
            self.resume_at = Some(from_ms);
            return;
        };
        self.resume_at = None;
        self.counted = from_ms > COUNTS_AFTER_MS;
        let heard = p.heard_ms();
        // A mesma música retomada no meio (clipe, capa regravada) é a mesma escuta.
        let same = from_ms > 0 && self.listening.as_ref().is_some_and(|l| l.track == t.id);
        self.flush_listening(heard);
        if !same {
            self.listening = Some(Listening::new(t.id, heard));
        }
        let Some(p) = &self.player else { return };
        p.load(self.showing.as_ref().map_or(Path::new(&t.path), |s| &s.clip.path), from_ms);
        self.prepared = None;
        self.announce(&t);
    }

    /// Conta ao resto (teclas de mídia, volume da próxima, sessão) o que toca agora.
    fn announce(&mut self, t: &Track) {
        self.prepare_next();
        if let Some(m) = &self.media {
            m.set_track(NowPlaying { duration_ms: self.duration_ms(), ..now_playing(t) });
        }
        self.publish_state();
        self.save();
    }

    /// Solta o arquivo enquanto `work` o reescreve. Gravar uma capa empurra o áudio
    /// para a frente, e quem estivesse lendo tocaria lixo. Depois segue de onde estava.
    pub fn with_file_free<R>(&mut self, path: &str, work: impl FnOnce() -> R) -> R {
        let loaded = self.resume_at.is_none() && self.showing.is_none() && self.current().is_some_and(|t| t.path == path);
        let (at, playing) = (self.position_ms(), self.is_playing());
        // A próxima pode ser justamente este arquivo.
        if let Some(p) = &self.player {
            p.set_next(None);
            self.prepared = None;
        }
        if loaded {
            if let Some(p) = &self.player {
                p.stop();
            }
        }
        let out = work();
        if loaded {
            if playing {
                let counted = self.counted;
                self.load_current(at);
                self.counted |= counted;
            } else {
                self.resume_at = Some(at);
            }
        }
        out
    }

    fn publish_state(&self) {
        if let Some(m) = &self.media {
            m.set_state(self.is_playing(), self.position_ms());
        }
    }

    // ------------------------------------------------------------- por quadro

    /// Mantém tudo andando. Roda em `App::logic`, que continua sendo chamado com a
    /// janela minimizada; em `ui` a música pararia no fim da faixa.
    pub fn tick(&mut self, ctx: &egui::Context, ffmpeg: Option<&Path>, auto_library: bool) {
        if self.player.is_none() {
            if let Some(ffmpeg) = ffmpeg {
                let wake = ctx.clone();
                let player = Player::new(ffmpeg.to_path_buf(), move || wake.request_repaint());
                player.set_sound(self.sound);
                player.set_device(self.device.clone());
                self.player = Some(player);
                self.apply_volume();
            }
        }
        if let (false, Some(ffmpeg)) = (self.read_started, ffmpeg) {
            self.read_started = true;
            self.read_pending(ffmpeg.to_path_buf(), ctx);
        }
        self.covers.tick(ctx);
        if self.epoch != library::epoch() {
            self.reload();
        }
        self.ingest_if_needed(auto_library, ctx);
        self.index_lyrics();
        if let Some(ffmpeg) = ffmpeg {
            self.look_at_new(ffmpeg, ctx);
        }

        while let Some(e) = self.player.as_ref().and_then(|p| p.next_event()) {
            match e {
                Event::Ended => {
                    self.failures = 0;
                    self.count_play();
                    if std::mem::take(&mut self.sleep_after_track) {
                        self.stop_here();
                    } else {
                        self.advance();
                    }
                }
                Event::Advanced { id, heard_ms } => self.on_advanced(id, heard_ms),
                Event::Failed(error) => self.on_failure(error),
            }
        }
        while let Some(k) = self.media.as_ref().and_then(|m| m.next_key()) {
            self.on_key(k);
        }
        if self.sleep_at.is_some_and(|t| Instant::now() >= t) {
            self.sleep_at = None;
            self.pause();
        }
        if self.is_playing() {
            let d = self.duration_ms();
            let enough = if d > 0 { COUNTS_AFTER_MS.min(d / 2) } else { COUNTS_AFTER_MS };
            if self.position_ms() >= enough {
                self.count_play();
            }
            if self.saved_at.elapsed() > SAVE_EVERY {
                self.save();
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        self.update_next();
    }

    /// Chegou música: olha o arquivo e, se a pessoa quis, mede o som.
    fn look_at_new(&mut self, ffmpeg: &Path, ctx: &egui::Context) {
        let unseen = self.tracks.iter().filter(|t| !t.missing && !self.facts.get(&t.id).is_some_and(|f| f.seen)).count();
        if unseen > 0 && unseen != self.looked_at && self.jobs.look.now().is_none() {
            // O mesmo tanto depois de olhar são arquivos que não abrem: não insiste.
            self.looked_at = unseen;
            self.jobs.look(&self.db_path, ctx);
        }
        let left = if self.measure_new && self.jobs.sound.now().is_none() { self.unmeasured() } else { 0 };
        if left > 0 && left != self.tried {
            self.tried = left;
            self.jobs.measure(&self.db_path, ffmpeg.to_path_buf(), ctx);
        }
    }

    /// Entrega ao player quem vem depois, quando a atual está chegando ao fim.
    /// Conferido a cada quadro: mexer na fila, no aleatório ou na repetição troca
    /// ou desfaz a preparada.
    fn update_next(&mut self) {
        let want = self.next_to_prepare();
        if want == self.prepared {
            return;
        }
        let Some(p) = &self.player else { return };
        p.set_next(want.and_then(|(id, how)| Some((id, Path::new(&self.track(id)?.path), how))));
        self.prepared = want;
    }

    fn next_to_prepare(&self) -> Option<(i64, mix::Transition)> {
        // Um clipe tem o som dele e termina do jeito dele.
        if self.showing.is_some() || self.resume_at.is_some() || self.sleep_after_track {
            return None;
        }
        let fixed = self.sound.crossfade as u64 * 1000;
        let plain = mix::Transition { fade_ms: fixed, ..Default::default() };
        let id = self.queue.peek()?;
        let next = self.track(id).filter(|t| !t.missing)?;
        let now = self.current()?;
        // Repetindo uma só, ela emenda em si mesma sem se misturar.
        let how = match self.queue.current == Some(id) {
            true => mix::Transition::default(),
            false if self.sound.smart => mix::transition(now, next, &self.facts, fixed),
            false => plain,
        };
        let end = if how.cut_ms > 0 { how.cut_ms } else { self.duration_ms() };
        near_end(end, self.position_ms(), how.fade_ms).then_some((id, how))
    }

    /// O player emendou a próxima sozinho: a fila e o resto alcançam.
    fn on_advanced(&mut self, id: i64, heard_ms: u64) {
        self.failures = 0;
        self.prepared = None;
        self.mark_counted();
        // A escuta que acabou vai só até o instante da troca.
        self.flush_listening(heard_ms);
        self.listening = None;
        match self.queue.next(true) {
            Some(t) if t == id => {
                self.counted = false;
                self.listening = Some(Listening::new(id, heard_ms));
                if let Some(t) = self.current().cloned() {
                    self.announce(&t);
                }
            }
            // A fila mudou no último instante: manda o que ela diz.
            Some(_) => self.load_current(0),
            None => self.finish(),
        }
    }

    /// Liga as teclas de mídia. Precisa da janela pronta, por isso fica fora do `new`.
    pub fn attach_media(&mut self, window: &impl raw_window_handle::HasWindowHandle, ctx: &egui::Context) {
        if self.media.is_none() {
            self.media = Some(MediaKeys::new(window, ctx));
        }
    }

    pub fn set_fresh_shuffle(&mut self, on: bool) {
        self.fresh_shuffle = on;
        self.refresh_hints();
    }

    /// O que o aleatório evita. Vale do próximo sorteio em diante.
    fn refresh_hints(&mut self) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let now = library::now_ms();
        let hint = |t: &Track| {
            let artist = self.artists.of(t.id).first().map_or(0, |a| {
                let mut h = DefaultHasher::new();
                artists::key(a).hash(&mut h);
                h.finish() | 1
            });
            let hours_ago = if t.last_played_at > 0 { ((now - t.last_played_at).max(0) / 3_600_000) as u32 } else { u32::MAX };
            (t.id, playqueue::Hint { artist, hours_ago })
        };
        let hints = self.fresh_shuffle.then(|| self.tracks.iter().map(hint).collect());
        self.queue.set_hints(hints);
    }

    /// "Sua semana": feita na segunda-feira e guardada até a próxima.
    fn refresh_week(&mut self) {
        let now = library::now_ms();
        let monday = smart::monday(now).to_string();
        let kept = self.lib.meta("week").and_then(|s| s.split_once('|').map(|(d, ids)| (d.to_string(), library::parse_ids(ids))));
        self.week = match kept {
            Some((d, ids)) if d == monday && !ids.is_empty() => ids,
            _ if self.tracks.is_empty() => Vec::new(),
            _ => {
                let mut plays: HashMap<i64, i64> = HashMap::new();
                for p in self.lib.plays_between(now - 35 * 24 * 60 * 60 * 1000, now + 1) {
                    *plays.entry(p.track).or_default() += p.plays;
                }
                let ids = smart::week(&self.tracks, &plays, now);
                self.lib.set_meta("week", &format!("{monday}|{}", library::join_ids(&ids)));
                ids
            }
        };
        let index = &self.index;
        self.week.retain(|id| index.contains_key(id));
    }

    /// Uma lista automática, pronta para tocar.
    pub fn smart_ids(&self, s: smart::Smart) -> Vec<i64> {
        match s {
            smart::Smart::Week => self.week.clone(),
            _ => s.ids(&self.tracks, library::now_ms()),
        }
    }

    /// Quantas ainda não tiveram o som medido.
    pub fn unmeasured(&self) -> usize {
        self.tracks.iter().filter(|t| !t.missing && !self.facts.get(&t.id).is_some_and(|f| f.measured || f.unreadable)).count()
    }

    /// Hora de dormir: a próxima fica pronta, parada no começo.
    fn stop_here(&mut self) {
        self.queue.next(true);
        self.finish();
    }

    fn advance(&mut self) {
        if self.queue.next(true).is_some() {
            return self.load_current(0);
        }
        self.finish();
    }

    /// Fim da lista: fica parada no começo da última, pronta para tocar de novo.
    fn finish(&mut self) {
        self.prepared = None;
        if let Some(p) = &self.player {
            p.stop();
        }
        self.resume_at = Some(0);
        if let Some(m) = &self.media {
            m.clear();
        }
        self.save();
    }

    fn on_failure(&mut self, error: String) {
        let Some(t) = self.current().cloned() else { return };
        // O problema é do clipe: a música continua boa.
        if let Some(s) = self.showing.take() {
            crate::applog::error(&format!("não tocou o clipe: {error}"));
            self.notices.lock().unwrap().push(Notice::Playback { title: t.title, error });
            return self.load_current(s.back_ms);
        }
        crate::applog::error(&format!("não tocou {}: {error}", t.path));
        let missing = !Path::new(&t.path).exists();
        if missing {
            self.lib.set_missing(t.id, true);
        }
        self.failures += 1;
        let give_up = self.failures >= MAX_FAILURES;
        self.notices.lock().unwrap().push(if give_up {
            Notice::GaveUp
        } else {
            Notice::Playback { title: t.title, error }
        });
        // Sem dispositivo de som, pular a faixa não adianta: a próxima falha igual.
        let no_device = !missing && self.failures == 1 && self.queue.repeat == Repeat::One;
        if !give_up && !no_device && self.queue.next(false).is_some() {
            self.load_current(0);
        } else {
            self.resume_at = Some(0);
            self.publish_state();
        }
    }

    fn on_key(&mut self, k: Key) {
        match k {
            Key::Play if !self.is_playing() => self.resume(),
            Key::Pause | Key::Stop if self.is_playing() => self.pause(),
            Key::Play | Key::Pause | Key::Stop => {}
            Key::Toggle => self.toggle(),
            Key::Next => self.next(),
            Key::Previous => self.prev(),
            Key::SeekTo(ms) => self.seek(ms),
            Key::SeekBy(ms) => self.seek(self.position_ms().saturating_add_signed(ms)),
        }
    }

    fn count_play(&mut self) {
        if self.mark_counted() {
            self.flush_listening(self.heard_ms());
        }
    }

    /// Soma a reprodução, uma vez por escuta. Diz se foi agora.
    fn mark_counted(&mut self) -> bool {
        if std::mem::replace(&mut self.counted, true) {
            return false;
        }
        let Some(id) = self.queue.current else { return false };
        self.lib.mark_played(id);
        if let Some(l) = self.listening.as_mut().filter(|l| l.track == id) {
            l.count();
        }
        true
    }

    /// Quanto o player já tocou, ao todo.
    fn heard_ms(&self) -> u64 {
        self.player.as_ref().map_or(0, |p| p.heard_ms())
    }

    fn flush_listening(&mut self, heard: u64) {
        if let Some(l) = self.listening.as_mut() {
            l.hear(heard);
            l.save(&self.lib);
        }
    }

    fn reload(&mut self) {
        self.epoch = library::epoch();
        self.tracks = self.lib.tracks();
        self.index = self.tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        self.artist_rules = self.lib.artist_rules();
        self.artist_images = self.lib.artist_images();
        self.artists = artists::Index::build(&self.tracks, &self.artist_rules);
        self.albums = albums::Index::build(&self.tracks, &self.artists);
        self.playlists = self.lib.playlists();
        self.links = self.lib.playlist_links();
        self.rule_lists = self.lib.rule_playlists();
        let now = library::now_ms();
        let ids = |r: &rules::RulePlaylist| (r.id, r.set.ids(&self.tracks, &self.artists, now));
        self.rule_ids = self.rule_lists.iter().map(ids).collect();
        self.members = self.lib.memberships();
        self.facts = self.lib.facts();
        self.folders = self.lib.folders();
        self.refresh_week();
        self.refresh_hints();
        self.clips = self.lib.clips();
        self.kept_clips = self.lib.clip_uses().into_iter().filter(|u| u.3).map(|u| u.0).collect();
        let index = &self.index;
        self.queue.retain(|id| index.contains_key(&id));
        if self.queue.current.is_some_and(|id| !self.index.contains_key(&id)) {
            if let Some(p) = &self.player {
                p.stop();
            }
            self.prepared = None;
            self.queue.current = None;
            self.resume_at = None;
            self.showing = None;
        }
    }

    pub fn save(&mut self) {
        self.saved_at = Instant::now();
        self.flush_listening(self.heard_ms());
        self.lib.save_playback(&SavedPlayback {
            track: self.queue.current,
            position_ms: self
                .song_position_ms()
                .unwrap_or_else(|| self.showing.as_ref().map_or(0, |s| s.back_ms)) as i64,
            volume: self.volume,
            muted: self.muted,
            shuffle: self.queue.shuffle,
            repeat: self.queue.repeat.as_u8(),
            context: self.queue.context.clone(),
            context_index: self.queue.context_index(),
            context_name: self.queue.context_name.clone(),
            user_queue: self.queue.user.clone(),
        });
    }

    // ------------------------------------------------------- segundo plano

    pub fn start_scan(&self, roots: Vec<PathBuf>, ctx: &egui::Context) {
        {
            let mut s = self.scan.lock().unwrap();
            if matches!(*s, ScanState::Running { .. }) {
                return;
            }
            *s = ScanState::Running { done: 0, total: 0 };
        }
        let (state, db, ctx) = (self.scan.clone(), self.db_path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = match Library::open(&db) {
                Ok(lib) => scan::scan(&lib, &roots, |done, total| {
                    *state.lock().unwrap() = ScanState::Running { done, total };
                    if done % 10 == 0 {
                        ctx.request_repaint();
                    }
                }),
                Err(_) => Default::default(),
            };
            *state.lock().unwrap() = ScanState::Done(result);
            ctx.request_repaint();
        });
    }

    /// Completa as faixas de bancos antigos. Só o banco muda, nunca o arquivo.
    fn read_pending(&self, ffmpeg: PathBuf, ctx: &egui::Context) {
        let (db, ctx) = (self.db_path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Ok(lib) = Library::open(&db) else { return };
            if lib.unread_tracks().is_empty() {
                return;
            }
            let fixed = scan::read_pending(&lib, Some(&ffmpeg));
            crate::applog::info(&format!("biblioteca: {fixed} faixas lidas de novo"));
            ctx.request_repaint();
        });
    }

    /// Inclui arquivos avulsos (arrastados para a janela), na playlist se houver.
    pub fn add_files(&self, files: Vec<PathBuf>, playlist: Option<i64>, ctx: &egui::Context) {
        let (db, ctx) = (self.db_path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Ok(lib) = Library::open(&db) else { return };
            let files = files.iter().flat_map(|f| {
                if f.is_dir() { scan::find_audio(f) } else { vec![f.clone()] }
            });
            let ids: Vec<i64> = files
                .filter(|f| scan::is_audio(f))
                .filter_map(|f| lib.add_track(&scan::read(&f)).ok())
                .map(|(id, _)| id)
                .collect();
            if let Some(p) = playlist {
                lib.add_to_playlist(p, &ids);
            }
            ctx.request_repaint();
        });
    }

    /// Traz para a biblioteca os downloads de música que terminaram.
    fn ingest_if_needed(&mut self, auto: bool, ctx: &egui::Context) {
        let epoch = crate::db::database::history_epoch();
        if epoch == self.ingest_epoch || self.ingesting.swap(true, Ordering::AcqRel) {
            return;
        }
        self.ingest_epoch = epoch;
        let (busy, db, ctx) = (self.ingesting.clone(), self.db_path.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Ok(lib) = Library::open(&db) {
                if let Err(e) = ingest(&lib, auto) {
                    crate::applog::error(&format!("downloads → biblioteca: {e}"));
                }
            }
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }
}

const INGESTED_KEY: &str = "ingested_history";

/// Percorre o histórico de música a partir do último item já visto. Com `auto`
/// desligado só entram os que uma importação de playlist está esperando.
fn ingest(lib: &Library, auto: bool) -> rusqlite::Result<()> {
    let from: i64 = lib.meta(INGESTED_KEY).and_then(|s| s.parse().ok()).unwrap_or(0);
    let rows: Vec<(i64, String, String, bool)> = lib
        .conn
        .prepare(
            "SELECT id, url, file_path, favorite FROM history \
             WHERE id > ?1 AND media_type = 'music' AND deleted = 0 ORDER BY id",
        )?
        .query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)))?
        .collect::<Result<_, _>>()?;
    for (id, url, path, favorite) in rows {
        let file = Path::new(&path);
        if (auto || lib.is_wanted(&url)) && scan::is_audio(file) && file.is_file() {
            let mut t = scan::read(file);
            t.liked = favorite;
            let (track, _) = lib.add_track(&t)?;
            lib.fulfil(&url, track);
        }
        lib.set_meta(INGESTED_KEY, &id.to_string());
    }
    Ok(())
}

/// Hora de preparar a próxima. Sem duração conhecida, prepara já.
fn near_end(duration_ms: u64, position_ms: u64, fade_ms: u64) -> bool {
    duration_ms == 0 || duration_ms.saturating_sub(position_ms) <= PREPARE_AHEAD_MS + fade_ms
}

fn now_playing(t: &Track) -> NowPlaying {
    NowPlaying {
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        path: t.path.clone(),
        duration_ms: t.duration_ms.max(0) as u64,
    }
}

pub fn art(t: &Track) -> Art {
    Art::Track(t.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::database::Database;

    fn setup() -> (tempfile::TempDir, PathBuf, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("lumen.db");
        let db = Database::open(&db_path);
        (dir, db_path, db)
    }

    fn download(db: &Database, dir: &Path, kind: &str, name: &str) {
        let file = dir.join(name);
        std::fs::write(&file, "x").unwrap();
        db.add_history(name, name, kind, "mp3", "best", "", &file.to_string_lossy(), None);
    }

    #[test]
    fn the_next_song_is_only_prepared_near_the_end() {
        assert!(!near_end(200_000, 0, 0) && !near_end(200_000, 189_000, 0));
        assert!(near_end(200_000, 190_000, 0) && near_end(8_000, 0, 0) && near_end(0, 5_000, 0));
        // O crossfade adianta a preparação no mesmo tanto.
        assert!(near_end(200_000, 184_000, 6_000) && !near_end(200_000, 183_000, 6_000));
    }

    /// Toca de verdade, mudo, no dispositivo de som: `cargo test -- --ignored playback`.
    #[test]
    #[ignore]
    fn gapless_playback_moves_the_queue_and_the_history_along() {
        // Três faixas de 3 s: qualquer folga grande seria silêncio entre elas.
        let (took, rows) = play_three(0);
        assert!(took < Duration::from_millis(10_500), "{took:?}");
        assert!(rows.iter().all(|(ms, n)| *n == 1 && (2_700..=3_300).contains(ms)), "{rows:?}");
    }

    #[test]
    #[ignore]
    fn crossfade_playback_overlaps_the_songs() {
        // Com 1 s de mistura em cada troca, os 9 s viram 7.
        let (took, rows) = play_three(1);
        assert!(took > Duration::from_millis(6_800) && took < Duration::from_millis(8_500), "{took:?}");
        let heard: i64 = rows.iter().map(|r| r.0).sum();
        assert!((6_700..=7_300).contains(&heard), "o trecho misturado conta uma vez: {rows:?}");
        assert!(rows.iter().all(|r| r.1 == 1), "{rows:?}");
    }

    #[test]
    #[ignore = "toca de verdade"]
    fn the_timer_stops_at_the_end_and_the_output_changes_mid_song() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("lumen.db");
        Database::open(&db_path);
        let ctx = egui::Context::default();
        let mut m = Music::new(db_path, &ctx).unwrap();
        m.set_volume(0.0);
        let ids: Vec<i64> = ["a", "b"]
            .iter()
            .map(|name| {
                let file = dir.path().join(format!("{name}.wav"));
                let make = ["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=4"];
                assert!(std::process::Command::new("ffmpeg").args(make).arg(&file).status().unwrap().success());
                m.lib.add_track(&scan::read(&file)).unwrap().0
            })
            .collect();
        m.tick(&ctx, Some(Path::new("ffmpeg")), false);
        m.play_all(ids.clone(), "t");
        m.sleep_after_track = true;
        let outputs = player::devices();
        assert!(!outputs.is_empty(), "há saída de som nesta máquina");
        let started = Instant::now();
        let mut switched = false;
        while started.elapsed() < Duration::from_secs(15) && (m.is_playing() || started.elapsed() < Duration::from_secs(1)) {
            std::thread::sleep(Duration::from_millis(50));
            m.tick(&ctx, Some(Path::new("ffmpeg")), false);
            if !switched && m.position_ms() > 1500 {
                switched = true;
                m.set_device(Some(outputs[outputs.len() - 1].0.clone()));
                assert!(m.is_playing() && m.position_ms() > 1400, "segue do mesmo ponto");
            }
        }
        assert!(switched && !m.is_playing(), "parou no fim da primeira");
        assert!(started.elapsed() > Duration::from_millis(3500), "tocou até o fim: {:?}", started.elapsed());
        assert_eq!((m.queue.current, m.position_ms(), m.sleep_after_track), (Some(ids[1]), 0, false), "a próxima espera no começo");
    }

    /// Toca três tons de 3 s em seguida e devolve o tempo levado e o histórico.
    fn play_three(crossfade: u8) -> (Duration, Vec<(i64, i64)>) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("lumen.db");
        Database::open(&db_path);
        let ctx = egui::Context::default();
        let mut m = Music::new(db_path, &ctx).unwrap();
        m.set_volume(0.0);
        m.set_sound(sound::Live { crossfade, ..Default::default() });
        let ids: Vec<i64> = ["a", "b", "c"]
            .iter()
            .map(|name| {
                let file = dir.path().join(format!("{name}.wav"));
                let ok = std::process::Command::new("ffmpeg")
                    .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=3"])
                    .arg(&file)
                    .status()
                    .unwrap();
                assert!(ok.success());
                m.lib.add_track(&scan::read(&file)).unwrap().0
            })
            .collect();
        let started = Instant::now();
        m.tick(&ctx, Some(Path::new("ffmpeg")), false);
        m.play_all(ids.clone(), "t");
        let mut seen = vec![ids[0]];
        while started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
            m.tick(&ctx, Some(Path::new("ffmpeg")), false);
            if let Some(id) = m.queue.current.filter(|id| seen.last() != Some(id)) {
                seen.push(id);
            }
            if !m.is_playing() {
                break;
            }
        }
        let took = started.elapsed();
        assert_eq!(seen, ids, "uma depois da outra");
        assert!(!m.is_playing(), "parou no fim da lista");
        for id in &ids {
            assert_eq!(m.track(*id).unwrap().play_count, 1);
        }
        let rows: Vec<(i64, i64)> = m
            .lib
            .conn
            .prepare("SELECT listened_ms, plays FROM plays ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(rows.len(), 3, "{rows:?}");
        (took, rows)
    }

    #[test]
    fn finished_downloads_enter_the_library_once() {
        let (dir, db_path, db) = setup();
        download(&db, dir.path(), "music", "Banda - Um.mp3");
        download(&db, dir.path(), "video", "clipe.mp4");
        let lib = Library::open(&db_path).unwrap();
        ingest(&lib, true).unwrap();
        assert_eq!(lib.tracks().len(), 1);
        // Tirou da biblioteca: não volta sozinha no próximo download.
        lib.remove_track(lib.tracks()[0].id);
        download(&db, dir.path(), "music", "Banda - Dois.mp3");
        ingest(&lib, true).unwrap();
        let titles: Vec<String> = lib.tracks().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Dois"]);
    }

    #[test]
    fn with_auto_off_only_imported_playlists_are_ingested() {
        let (dir, db_path, db) = setup();
        let lib = Library::open(&db_path).unwrap();
        let p = lib.create_playlist("Importada").unwrap();
        lib.want("quero.mp3", p, 1024, "Título certo", "Artista");
        download(&db, dir.path(), "music", "avulsa.mp3");
        download(&db, dir.path(), "music", "quero.mp3");
        ingest(&lib, false).unwrap();
        let tracks = lib.tracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!((tracks[0].title.as_str(), tracks[0].artist.as_str()), ("Título certo", "Artista"));
        assert_eq!(lib.playlist_tracks(p), [tracks[0].id]);
    }
}
