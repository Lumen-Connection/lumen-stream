//! Saída de áudio. Quem decodifica é o ffmpeg que o app já instala, então tudo o
//! que ele converte também toca aqui (opus, m4a, flac, wma…), sem um decodificador
//! por formato.
//!
//! A próxima da fila pode ser entregue antes da hora (`set_next`): ela já vai
//! decodificando e entra no mesmo fluxo, sem silêncio entre as duas, ou por cima
//! do final da atual (crossfade).
//!
//! Uma thread própria cuida do dispositivo: o `MixerDeviceSink` não pode viajar
//! entre threads em toda plataforma, e abrir o dispositivo chega a levar centenas
//! de milissegundos, o que travaria a janela.

use std::collections::VecDeque;
use std::io::Read;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rodio::{DeviceSinkBuilder, MixerDeviceSink, Source};

use super::loudness::{self, Slot};
use super::mix::Transition;
use super::sound::{Live, MAX_CROSSFADE_SECS, Processor};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// Quadros por bloco lido do ffmpeg (~43 ms) e blocos guardados (~1,4 s).
const CHUNK_FRAMES: usize = 2048;
const CHUNKS: usize = 32;
/// Pausado por mais que isto, o dispositivo é solto: um fluxo de áudio aberto
/// impede o Windows de suspender o computador.
const RELEASE_AFTER: Duration = Duration::from_secs(20);
/// De quantas em quantas amostras o deck confere se já é hora do crossfade.
const FADE_CHECK: u64 = 128;
/// Quanto a música espera pela medida de volume antes de tocar sem ela.
const WAIT_LOUDNESS: Duration = Duration::from_millis(2500);

enum Cmd {
    Load { path: PathBuf, from_ms: u64, generation: u64 },
    Play,
    Pause,
    Seek(u64),
    Volume(f32),
    Stop,
    /// Os controles de som mudaram.
    Sound,
    /// Saída escolhida; `None` = a padrão do sistema.
    Device(Option<String>),
    /// Próxima da fila: medir antes de chegar a vez dela.
    Prepare(PathBuf),
    /// Quem entra quando esta acabar, ou ninguém.
    Next(Option<(i64, PathBuf, Transition)>),
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// A música chegou ao fim sozinha.
    Ended,
    /// A música acabou e a que estava preparada (`id`) já está tocando.
    /// `heard_ms` é o [`Player::heard_ms`] no instante da troca.
    Advanced { id: i64, heard_ms: u64 },
    Failed(String),
}

#[derive(Default)]
struct Shared {
    playing: AtomicBool,
    /// Posição = `start_ms` + amostras já entregues ao dispositivo.
    start_ms: AtomicU64,
    samples: Mutex<Arc<AtomicU64>>,
    /// Amostras tocadas desde que o app abriu. Ao contrário do relógio, nunca volta.
    heard: AtomicU64,
    /// Muda a cada música pedida: o que sobrou da anterior não vale mais.
    generation: AtomicU64,
    events: Mutex<VecDeque<(u64, Event)>>,
    sound: Mutex<Live>,
    next: Mutex<Option<Upcoming>>,
    /// Troca feita pela thread do dispositivo, ainda não anotada pela de áudio.
    switched: Mutex<Option<Switched>>,
}

/// A próxima, já decodificando, à espera da vez.
struct Upcoming {
    id: i64,
    path: PathBuf,
    /// Quantas amostras ela toca por cima do final da atual.
    fade: u64,
    /// Onde a atual deve acabar, em ms do arquivo dela; 0 = no fim de verdade.
    cut_ms: u64,
    /// De onde esta começa.
    from_ms: u64,
    source: FfmpegSource,
}

struct Switched {
    generation: u64,
    id: i64,
    current: Current,
    heard_ms: u64,
}

pub struct Player {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
}

impl Player {
    /// `wake` é chamado quando há evento novo, para a interface acordar.
    pub fn new(ffmpeg: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared::default());
        let worker_ffmpeg = ffmpeg.clone();
        let worker = Worker {
            ffmpeg,
            shared: shared.clone(),
            loudness: loudness::Store::new(
                worker_ffmpeg,
                crate::paths::data_dir().join("loudness.json"),
            ),
            wake: Box::new(wake),
            device: None,
            out: None,
            lost: Arc::default(),
            current: None,
            generation: 0,
            volume: 0.8,
            idle_since: None,
        };
        std::thread::Builder::new()
            .name("lumen-audio".into())
            .spawn(move || worker.run(rx))
            .expect("thread de áudio");
        Player { tx, shared }
    }

    pub fn load(&self, path: &Path, from_ms: u64) {
        self.shared.playing.store(true, Ordering::Relaxed);
        let generation = self.new_generation();
        self.set_clock(from_ms);
        self.send(Cmd::Load { path: path.to_path_buf(), from_ms, generation });
    }

    pub fn play(&self) {
        self.shared.playing.store(true, Ordering::Relaxed);
        self.send(Cmd::Play);
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.send(Cmd::Pause);
    }

    pub fn seek(&self, ms: u64) {
        self.set_clock(ms);
        self.send(Cmd::Seek(ms));
    }

    /// `v` de 0 a 1. A curva é quadrática: o ouvido percebe volume em escala
    /// logarítmica, e a linear concentra toda a diferença no começo do controle.
    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.send(Cmd::Volume(v * v));
    }

    /// Equalizador e normalização; valem na hora, inclusive na música tocando.
    pub fn set_sound(&self, live: Live) {
        *self.shared.sound.lock().unwrap() = live;
        self.send(Cmd::Sound);
    }

    pub fn set_device(&self, id: Option<String>) {
        self.send(Cmd::Device(id));
    }

    pub fn prepare(&self, path: &Path) {
        self.send(Cmd::Prepare(path.to_path_buf()));
    }

    /// Deixa a faixa `id` pronta para entrar assim que a atual acabar, ou
    /// `fade_ms` antes, por cima dela, pulando o silêncio que a passagem mandar.
    /// `None` desfaz. Carregar outra música ou parar também desfaz.
    pub fn set_next(&self, next: Option<(i64, &Path, Transition)>) {
        self.send(Cmd::Next(next.map(|(id, path, how)| (id, path.to_path_buf(), how))));
    }

    pub fn stop(&self) {
        self.new_generation();
        self.shared.playing.store(false, Ordering::Relaxed);
        self.set_clock(0);
        self.send(Cmd::Stop);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    pub fn position_ms(&self) -> u64 {
        self.shared.position_ms()
    }

    /// Quanto som saiu ao todo: pausa, silêncio de espera e saltos não contam.
    pub fn heard_ms(&self) -> u64 {
        to_ms(self.shared.heard.load(Ordering::Relaxed))
    }

    pub fn next_event(&self) -> Option<Event> {
        let now = self.shared.generation.load(Ordering::Acquire);
        let mut events = self.shared.events.lock().unwrap();
        std::iter::from_fn(|| events.pop_front()).find(|(g, _)| *g == now).map(|(_, e)| e)
    }

    fn new_generation(&self) -> u64 {
        self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Já mostra a posição nova, sem esperar a thread de áudio atender.
    fn set_clock(&self, ms: u64) {
        self.shared.restart_clock(ms);
    }

    fn send(&self, cmd: Cmd) {
        self.tx.send(cmd).ok();
    }
}

impl Shared {
    fn position_ms(&self) -> u64 {
        // Os dois sob a mesma trava: a troca de faixa muda o par de uma vez.
        let samples = self.samples.lock().unwrap();
        self.start_ms.load(Ordering::Relaxed) + to_ms(samples.load(Ordering::Relaxed))
    }

    /// Contador novo a cada trecho: o antigo pode ainda receber amostras da fonte
    /// que está sendo descartada.
    fn restart_clock(&self, ms: u64) -> Arc<AtomicU64> {
        let fresh = Arc::new(AtomicU64::new(0));
        let mut slot = self.samples.lock().unwrap();
        *slot = fresh.clone();
        self.start_ms.store(ms, Ordering::Relaxed);
        fresh
    }
}

fn to_ms(samples: u64) -> u64 {
    samples * 1000 / (RATE as u64 * CHANNELS as u64)
}

/// Sempre em quadros inteiros.
fn to_samples(ms: u64) -> u64 {
    ms * RATE as u64 / 1000 * CHANNELS as u64
}

struct Output {
    // A ordem importa: o player sai antes do dispositivo que ele alimenta.
    player: Option<rodio::Player>,
    device: MixerDeviceSink,
}

struct Current {
    path: PathBuf,
    done: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

impl Current {
    fn of(path: PathBuf, source: &FfmpegSource) -> Self {
        Current { path, done: source.done.clone(), error: source.error.clone() }
    }
}

struct Worker {
    ffmpeg: PathBuf,
    shared: Arc<Shared>,
    loudness: Arc<loudness::Store>,
    wake: Box<dyn Fn() + Send>,
    out: Option<Output>,
    lost: Arc<AtomicBool>,
    /// Dispositivo escolhido (id do sistema).
    device: Option<String>,
    current: Option<Current>,
    /// Da música pedida por último.
    generation: u64,
    volume: f32,
    idle_since: Option<Instant>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => {
                    // Arrastar a barra manda uma enxurrada de Seek; só o último conta.
                    let mut cmd = cmd;
                    while let Cmd::Seek(_) = cmd {
                        match rx.try_recv() {
                            Ok(next @ Cmd::Seek(_)) => cmd = next,
                            Ok(next) => {
                                self.handle(cmd);
                                cmd = next;
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    self.handle(cmd);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.tick();
        }
    }

    /// Anota a troca que a thread do dispositivo tenha feito. Vem antes de
    /// qualquer comando: um salto tem de cair na música que está tocando.
    fn absorb(&mut self) {
        let switched = self.shared.switched.lock().unwrap().take();
        if let Some(s) = switched.filter(|s| s.generation == self.generation) {
            self.current = Some(s.current);
            self.emit(Event::Advanced { id: s.id, heard_ms: s.heard_ms });
        }
    }

    fn drop_next(&self) {
        *self.shared.next.lock().unwrap() = None;
    }

    fn handle(&mut self, cmd: Cmd) {
        self.absorb();
        match cmd {
            Cmd::Load { path, from_ms, generation } => {
                self.generation = generation;
                self.drop_next();
                self.start(path, from_ms)
            }
            Cmd::Seek(ms) => {
                if let Some(path) = self.current.as_ref().map(|c| c.path.clone()) {
                    if self.wants_play() {
                        self.start(path, ms);
                    } else {
                        // Pausado: guarda a posição e decodifica só ao dar play.
                        self.shared.restart_clock(ms);
                        self.drop_source();
                    }
                }
            }
            Cmd::Play => match self.out.as_ref().and_then(|o| o.player.as_ref()) {
                Some(p) => p.play(),
                None => {
                    if let Some(path) = self.current.as_ref().map(|c| c.path.clone()) {
                        self.start(path, self.shared.position_ms());
                    }
                }
            },
            Cmd::Pause => {
                if let Some(p) = self.out.as_ref().and_then(|o| o.player.as_ref()) {
                    p.pause();
                }
            }
            Cmd::Volume(v) => {
                self.volume = v;
                if let Some(p) = self.out.as_ref().and_then(|o| o.player.as_ref()) {
                    p.set_volume(v);
                }
            }
            Cmd::Stop => {
                self.drop_source();
                self.drop_next();
                self.current = None;
            }
            Cmd::Sound => {
                if let Some(path) = self.current.as_ref().map(|c| c.path.clone()) {
                    self.measure(&path);
                }
            }
            Cmd::Device(id) => {
                if self.device != id {
                    self.device = id;
                    // O mesmo caminho do fone desconectado: reabre e segue do ponto.
                    self.lost.store(true, Ordering::Relaxed);
                }
            }
            Cmd::Prepare(path) => self.measure(&path),
            Cmd::Next(next) => {
                // Se não abrir, a troca acontece do jeito comum e o erro aparece lá.
                let upcoming = next.filter(|(_, path, _)| path.exists()).and_then(|(id, path, how)| {
                    self.measure(&path);
                    let source = self.decode(&path, how.from_ms, Arc::default()).ok()?;
                    Some(Upcoming { id, path, fade: to_samples(how.fade_ms), cut_ms: how.cut_ms, from_ms: how.from_ms, source })
                });
                *self.shared.next.lock().unwrap() = upcoming;
            }
        }
    }

    fn decode(&self, path: &Path, from_ms: u64, clock: Arc<AtomicU64>) -> std::io::Result<FfmpegSource> {
        // Para saber a tempo onde o arquivo acaba, o que fica decodificado à
        // frente precisa cobrir o crossfade inteiro.
        let live = *self.shared.sound.lock().unwrap();
        let ahead_ms = (live.crossfade as u64 * 1000).max(if live.smart { 6000 } else { 0 });
        let chunks = CHUNKS + (to_samples(ahead_ms) / (CHUNK_FRAMES as u64 * CHANNELS as u64)) as usize;
        let mut source = FfmpegSource::spawn(&self.ffmpeg, path, from_ms, clock, chunks)?;
        source.shape = Some(Shaping::new(self.shared.clone(), self.loudness.slot(path)));
        Ok(source)
    }

    fn measure(&self, path: &Path) {
        if self.shared.sound.lock().unwrap().level.is_some() {
            self.loudness.measure(path);
        }
    }

    fn wants_play(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    fn drop_source(&mut self) {
        if let Some(o) = self.out.as_mut() {
            o.player = None;
        }
    }

    fn start(&mut self, path: PathBuf, from_ms: u64) {
        self.drop_source();
        self.idle_since = None;
        if !path.exists() {
            self.current = None;
            return self.fail("arquivo não encontrado".into());
        }
        if self.out.is_none() {
            match open_device(self.device.as_deref(), &self.lost) {
                Ok(device) => self.out = Some(Output { player: None, device }),
                Err(e) => return self.fail(format!("saída de áudio indisponível: {e}")),
            }
        }
        let clock = self.shared.restart_clock(from_ms);
        self.measure(&path);
        let source = match self.decode(&path, from_ms, clock) {
            Ok(s) => s,
            Err(e) => return self.fail(format!("ffmpeg: {e}")),
        };
        self.current = Some(Current::of(path, &source));
        let out = self.out.as_mut().expect("dispositivo aberto acima");
        let player = rodio::Player::connect_new(out.device.mixer());
        player.set_volume(self.volume);
        player.append(Deck::new(source, self.shared.clone(), self.generation));
        if !self.shared.playing.load(Ordering::Relaxed) {
            player.pause();
        }
        out.player = Some(player);
    }

    fn fail(&mut self, msg: String) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.emit(Event::Failed(msg));
    }

    fn emit(&self, e: Event) {
        self.shared.events.lock().unwrap().push_back((self.generation, e));
        (self.wake)();
    }

    fn tick(&mut self) {
        self.absorb();
        // Fone desconectado, placa trocada: reabre no dispositivo padrão de agora
        // e segue do mesmo ponto.
        if self.lost.swap(false, Ordering::Relaxed) {
            let at = self.shared.position_ms();
            self.out = None;
            if self.wants_play() {
                if let Some(path) = self.current.as_ref().map(|c| c.path.clone()) {
                    self.start(path, at);
                }
            }
        }

        let ended = self.current.as_ref().is_some_and(|c| c.done.load(Ordering::Acquire))
            && self.out.as_ref().is_some_and(|o| o.player.is_some());
        if ended {
            let error = self.current.as_ref().and_then(|c| c.error.lock().unwrap().take());
            self.drop_source();
            match error {
                Some(e) => self.fail(e),
                None => self.emit(Event::Ended),
            }
        }

        if self.wants_play() || self.out.is_none() {
            self.idle_since = None;
        } else if self.idle_since.get_or_insert_with(Instant::now).elapsed() > RELEASE_AFTER {
            let at = self.shared.position_ms();
            self.out = None;
            self.shared.restart_clock(at);
        }
    }
}

/// Abre a saída escolhida. Se ela não estiver ligada, toca na padrão do sistema.
fn open_device(chosen: Option<&str>, lost: &Arc<AtomicBool>) -> Result<MixerDeviceSink, String> {
    use rodio::cpal::traits::HostTrait;
    let open = |b: DeviceSinkBuilder| {
        let lost = lost.clone();
        let on_error = move |e: rodio::cpal::Error| {
            crate::applog::error(&format!("áudio: {e}"));
            lost.store(true, Ordering::Relaxed);
        };
        b.with_error_callback(on_error).open_sink_or_fallback()
    };
    let device = chosen.and_then(|id| rodio::cpal::default_host().device_by_id(&id.parse().ok()?));
    let picked = device.and_then(|d| {
        let opened = DeviceSinkBuilder::from_device(d).and_then(&open);
        opened.inspect_err(|e| crate::applog::error(&format!("saída escolhida: {e}"))).ok()
    });
    let mut device = match picked {
        Some(d) => d,
        None => DeviceSinkBuilder::from_default_device().and_then(&open).map_err(|e| e.to_string())?,
    };
    device.log_on_drop(false);
    Ok(device)
}

/// Saídas ligadas agora: id do sistema e nome. Pode demorar; chame fora da interface.
pub fn devices() -> Vec<(String, String)> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let Ok(list) = rodio::cpal::default_host().output_devices() else { return Vec::new() };
    list.filter_map(|d| Some((d.id().ok()?.to_string(), d.description().ok()?.name().to_string()))).collect()
}

/// O que os controles de som fazem com uma música.
struct Shaping {
    shared: Arc<Shared>,
    loudness: Slot,
    processor: Processor,
    born: Instant,
    started: bool,
}

impl Shaping {
    fn new(shared: Arc<Shared>, loudness: Slot) -> Self {
        let processor = Processor::new(RATE as f32);
        Shaping { shared, loudness, processor, born: Instant::now(), started: false }
    }

    /// Emendando duas músicas, os filtros seguem de onde estavam (zerá-los
    /// estalaria); só o ganho passa direto para o da nova.
    fn follow(&mut self, previous: &mut Shaping) {
        std::mem::swap(&mut self.processor, &mut previous.processor);
        self.processor.new_track();
    }

    /// Segurar o começo um instante é melhor que tocar alto e abaixar no meio.
    fn waiting(&self) -> bool {
        !self.started
            && self.shared.sound.lock().unwrap().level.is_some()
            && self.loudness.value.get().is_none()
            && self.born.elapsed() < WAIT_LOUDNESS
    }

    fn apply(&mut self, chunk: &mut [f32]) {
        self.started = true;
        let live = *self.shared.sound.lock().unwrap();
        let measured = self.loudness.value.get().copied().flatten();
        let gain = live.level.zip(measured).map_or(0.0, |(level, l)| level.gain_db(l));
        self.processor.process(chunk, live.eq, gain);
    }
}

/// O PCM de um arquivo, vindo do ffmpeg.
struct FfmpegSource {
    rx: Receiver<Vec<f32>>,
    buf: std::vec::IntoIter<f32>,
    /// Amostras deste arquivo já entregues ao dispositivo.
    clock: Arc<AtomicU64>,
    /// Amostras já tiradas daqui, e quantas são ao todo, quando o ffmpeg termina.
    taken: u64,
    total: Arc<AtomicU64>,
    /// De que ponto do arquivo se começou a ler.
    origin_ms: u64,
    done: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    shape: Option<Shaping>,
}

impl FfmpegSource {
    fn spawn(
        ffmpeg: &Path,
        path: &Path,
        from_ms: u64,
        clock: Arc<AtomicU64>,
        chunks: usize,
    ) -> std::io::Result<Self> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
        if from_ms > 0 {
            cmd.args(["-ss", &format!("{:.3}", from_ms as f64 / 1000.0)]);
        }
        cmd.arg("-i").arg(path).args(["-map", "0:a:0", "-f", "f32le", "-ac"]);
        cmd.args([&CHANNELS.to_string(), "-ar", &RATE.to_string(), "-"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let child = cmd.spawn()?;
        let (tx, rx) = sync_channel(chunks);
        let error = Arc::new(Mutex::new(None));
        let slot = error.clone();
        let total = Arc::new(AtomicU64::new(u64::MAX));
        let length = total.clone();
        std::thread::Builder::new().name("lumen-decode".into()).spawn(move || {
            if let Some(e) = pump(child, &tx, &length) {
                *slot.lock().unwrap() = Some(e);
            }
            // O canal só fecha depois do erro anotado: quem vê o fim já o encontra.
            drop(tx);
        })?;
        Ok(FfmpegSource {
            rx,
            buf: Vec::new().into_iter(),
            clock,
            taken: 0,
            total,
            origin_ms: from_ms,
            done: Arc::default(),
            error,
            shape: None,
        })
    }

    /// Amostras no arquivo (do ponto de partida em diante), se já se sabe.
    fn length(&self) -> Option<u64> {
        Some(self.total.load(Ordering::Acquire)).filter(|n| *n != u64::MAX)
    }

    /// A próxima amostra, sem nunca esperar pelo ffmpeg.
    fn pull(&mut self) -> Pull {
        loop {
            if let Some(s) = self.buf.next() {
                self.taken += 1;
                return Pull::Sample(s);
            }
            if self.shape.as_ref().is_some_and(Shaping::waiting) {
                return Pull::Wait;
            }
            match self.rx.try_recv() {
                Ok(mut chunk) => {
                    if let Some(shape) = self.shape.as_mut() {
                        shape.apply(&mut chunk);
                    }
                    self.buf = chunk.into_iter();
                }
                Err(TryRecvError::Empty) => return Pull::Wait,
                Err(TryRecvError::Disconnected) => return Pull::End,
            }
        }
    }
}

enum Pull {
    Sample(f32),
    /// Ainda não chegou.
    Wait,
    End,
}

/// Lê o ffmpeg até o fim ou até a fonte ser descartada (pular faixa, seek).
/// Devolve o erro só se nada tocou: um arquivo com o final danificado toca até
/// onde der.
fn pump(mut child: std::process::Child, tx: &SyncSender<Vec<f32>>, total: &AtomicU64) -> Option<String> {
    let mut out = child.stdout.take()?;
    let mut raw = vec![0u8; CHUNK_FRAMES * CHANNELS as usize * 4];
    let mut sent = 0u64;
    let mut dropped = false;
    loop {
        let n = read_full(&mut out, &mut raw);
        // Só quadros inteiros, senão os canais trocam de lado.
        let n = n - n % (CHANNELS as usize * 4);
        if n == 0 {
            break;
        }
        sent += n as u64 / 4;
        let chunk =
            raw[..n].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        if tx.send(chunk).is_err() {
            dropped = true;
            break;
        }
    }
    total.store(sent, Ordering::Release);
    if dropped || sent > 0 {
        child.kill().ok();
        child.wait().ok();
        return None;
    }
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        e.read_to_string(&mut err).ok();
    }
    child.wait().ok();
    let last = err.lines().last().unwrap_or("arquivo sem áudio").trim().to_string();
    Some(last)
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

/// O que o dispositivo toca: a faixa atual e, sem intervalo, a que estiver
/// preparada. `next()` roda na thread do dispositivo e por isso nunca espera:
/// sem dados prontos, devolve silêncio.
struct Deck {
    track: FfmpegSource,
    /// A que está saindo, durante um crossfade.
    tail: Option<Tail>,
    /// Segundo canal do quadro já misturado.
    mixed: Option<f32>,
    silence: usize,
    shared: Arc<Shared>,
    generation: u64,
}

impl Deck {
    fn new(track: FfmpegSource, shared: Arc<Shared>, generation: u64) -> Self {
        Deck { track, tail: None, mixed: None, silence: 0, shared, generation }
    }

    /// Já é hora de a preparada entrar? Devolve a duração da mistura; zero troca de
    /// uma vez, onde a música acabou e só sobrou silêncio.
    fn fade_due(&self) -> Option<u64> {
        if self.tail.is_some() || self.track.taken % FADE_CHECK != 0 {
            return None;
        }
        let next = self.shared.next.try_lock().ok()?;
        let up = next.as_ref()?;
        // O fim marcado conta do começo do arquivo; as amostras, de onde se leu.
        let cut = (up.cut_ms > self.track.origin_ms).then(|| to_samples(up.cut_ms - self.track.origin_ms));
        let length = match (cut, self.track.length()) {
            (Some(c), Some(n)) => c.min(n),
            (c, n) => c.or(n)?,
        };
        let left = length.saturating_sub(self.track.taken);
        if cut.is_some() && left == 0 && self.track.length() != Some(length) {
            return Some(0);
        }
        if up.fade == 0 || left == 0 || left > to_samples(MAX_CROSSFADE_SECS as u64 * 1000) {
            return None;
        }
        // Nenhuma das duas passa mais da metade do seu tempo misturada.
        let cap = up.fade.min(length / 2).min(up.source.length().map_or(u64::MAX, |n| n / 2));
        let cap = cap - cap % CHANNELS as u64;
        (left <= cap && left >= CHANNELS as u64).then_some(left)
    }

    /// Um quadro da mistura: a que sai abaixa e a que entra sobe, com potência
    /// constante para o volume não afundar no meio.
    fn mix(&mut self) -> [f32; 2] {
        let incoming = frame(&mut self.track);
        if incoming.is_some() {
            self.track.clock.fetch_add(CHANNELS as u64, Ordering::Relaxed);
        }
        let Some(tail) = self.tail.as_mut() else { return incoming.unwrap_or_default() };
        let outgoing = frame(&mut tail.source);
        let t = (tail.pos as f32 / tail.len as f32).min(1.0) * std::f32::consts::FRAC_PI_2;
        let (up, down) = (t.sin(), t.cos());
        tail.pos += CHANNELS as u64;
        let over = tail.pos >= tail.len || outgoing.is_none();
        if incoming.is_some() || outgoing.is_some() {
            self.shared.heard.fetch_add(CHANNELS as u64, Ordering::Relaxed);
        }
        if over {
            self.tail = None;
        }
        let (a, b) = (incoming.unwrap_or_default(), outgoing.unwrap_or_default());
        std::array::from_fn(|i| (a[i] * up + b[i] * down).clamp(-1.0, 1.0))
    }

    /// Passa para a preparada. O relógio passa a ser o dela. Com `fade`, a atual
    /// ainda toca essa quantidade de amostras por baixo.
    fn advance(&mut self, fade: Option<u64>) -> bool {
        let mut next = self.shared.next.lock().unwrap();
        if next.is_none() {
            return false;
        }
        let mut clock = self.shared.samples.lock().unwrap();
        // Alguém já pediu um salto ou outra música: este fluxo está de saída.
        if !Arc::ptr_eq(&clock, &self.track.clock) {
            return false;
        }
        let Some(mut up) = next.take() else { return false };
        *clock = up.source.clock.clone();
        self.shared.start_ms.store(up.from_ms, Ordering::Relaxed);
        drop(clock);
        if fade.is_none() {
            if let (Some(old), Some(new)) = (self.track.shape.as_mut(), up.source.shape.as_mut()) {
                new.follow(old);
            }
        }
        *self.shared.switched.lock().unwrap() = Some(Switched {
            generation: self.generation,
            id: up.id,
            current: Current::of(up.path, &up.source),
            heard_ms: to_ms(self.shared.heard.load(Ordering::Relaxed)),
        });
        let outgoing = std::mem::replace(&mut self.track, up.source);
        self.tail = fade.map(|len| Tail { source: outgoing, pos: 0, len });
        true
    }
}

struct Tail {
    source: FfmpegSource,
    pos: u64,
    len: u64,
}

/// O próximo quadro inteiro, ou `None` se não há o que tocar agora. Os canais
/// chegam sempre juntos, então um quadro nunca fica pela metade.
fn frame(source: &mut FfmpegSource) -> Option<[f32; 2]> {
    let Pull::Sample(left) = source.pull() else { return None };
    let right = match source.pull() {
        Pull::Sample(s) => s,
        _ => 0.0,
    };
    Some([left, right])
}

impl Iterator for Deck {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(s) = self.mixed.take() {
            return Some(s);
        }
        if self.silence > 0 {
            self.silence -= 1;
            return Some(0.0);
        }
        loop {
            if let Some(len) = self.fade_due() {
                self.advance(Some(len).filter(|n| *n > 0));
            }
            if self.tail.is_some() {
                let [left, right] = self.mix();
                self.mixed = Some(right);
                return Some(left);
            }
            match self.track.pull() {
                Pull::Sample(s) => {
                    self.track.clock.fetch_add(1, Ordering::Relaxed);
                    self.shared.heard.fetch_add(1, Ordering::Relaxed);
                    return Some(s);
                }
                Pull::Wait => {
                    // ~1,3 ms de silêncio, em quadros inteiros. Não conta no relógio.
                    self.silence = 64 * CHANNELS as usize - 1;
                    return Some(0.0);
                }
                Pull::End => {
                    if !self.advance(None) {
                        self.track.done.store(true, Ordering::Release);
                        return None;
                    }
                }
            }
        }
    }
}

impl Source for Deck {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> NonZeroU16 {
        const { NonZeroU16::new(CHANNELS).unwrap() }
    }
    fn sample_rate(&self) -> NonZeroU32 {
        const { NonZeroU32::new(RATE).unwrap() }
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(rx: Receiver<Vec<f32>>) -> FfmpegSource {
        FfmpegSource {
            rx,
            buf: Vec::new().into_iter(),
            clock: Arc::default(),
            taken: 0,
            total: Arc::new(AtomicU64::new(u64::MAX)),
            origin_ms: 0,
            done: Arc::default(),
            error: Arc::default(),
            shape: None,
        }
    }

    /// Um deck com a faixa que lê de `rx` no relógio do player.
    fn deck(rx: Receiver<Vec<f32>>) -> Deck {
        let shared = Arc::new(Shared::default());
        let mut track = source(rx);
        track.clock = shared.restart_clock(0);
        Deck::new(track, shared, 1)
    }

    /// Um arquivo inteiro já decodificado.
    fn whole(samples: &[f32]) -> Receiver<Vec<f32>> {
        let (tx, rx) = sync_channel(1);
        tx.send(samples.to_vec()).unwrap();
        rx
    }

    /// Prepara a faixa 7 ("b") no deck, já decodificada.
    fn prepare(d: &Deck, samples: &[f32], fade: u64) {
        let next = source(whole(samples));
        next.total.store(samples.len() as u64, Ordering::Release);
        *d.shared.next.lock().unwrap() =
            Some(Upcoming { id: 7, path: "b".into(), fade, cut_ms: 0, from_ms: 0, source: next });
    }

    #[test]
    fn crossfade_overlaps_the_end_without_dipping_or_swapping_channels() {
        // Esquerda e direita diferentes: se um canal escorregar, aparece.
        let stereo = |l: f32, r: f32, frames: usize| [l, r].repeat(frames);
        let mut d = deck(whole(&stereo(0.5, 0.25, 1024)));
        d.track.total.store(2048, Ordering::Release);
        prepare(&d, &stereo(0.3, 0.1, 1024), 512);
        let heard: Vec<f32> = std::iter::from_fn(|| d.next()).collect();
        // 1024 + 1024 quadros, com 256 deles sobrepostos.
        assert_eq!(heard.len(), 2048 * 2 - 512);
        assert_eq!(&heard[..2], [0.5, 0.25]);
        assert_eq!(&heard[heard.len() - 2..], [0.3, 0.1]);
        let start = 2048 - 512;
        assert_eq!(&heard[start..start + 2], [0.5, 0.25], "começa inteira na que sai");
        let middle = [heard[start + 256], heard[start + 257]];
        let k = std::f32::consts::FRAC_1_SQRT_2;
        assert!((middle[0] - 0.8 * k).abs() < 0.01 && (middle[1] - 0.35 * k).abs() < 0.01, "{middle:?}");
        let s = d.shared.switched.lock().unwrap().take().expect("avisou no começo da mistura");
        assert_eq!(s.heard_ms, to_ms(start as u64));
        assert_eq!(d.shared.samples.lock().unwrap().load(Ordering::Relaxed), 2048);
        assert_eq!(d.shared.heard.load(Ordering::Relaxed), heard.len() as u64);
    }

    #[test]
    fn a_marked_ending_jumps_over_the_silence_on_both_sides() {
        // 1 s de som e 1 s de silêncio; a próxima foi lida já a partir dos 3 s.
        let n = to_samples(1000) as usize;
        let mut song = vec![0.5; n];
        song.extend(vec![0.0; n]);
        let mut d = deck(whole(&song));
        prepare(&d, &vec![0.3; n], 0);
        {
            let mut next = d.shared.next.lock().unwrap();
            let up = next.as_mut().unwrap();
            (up.cut_ms, up.from_ms) = (1000, 3000);
        }
        let first: Vec<f32> = (0..n).map(|_| d.next().unwrap()).collect();
        assert!(first.iter().all(|s| *s == 0.5));
        assert_eq!(d.next(), Some(0.3), "sem silêncio no meio");
        assert_eq!(d.shared.position_ms(), 3000, "o relógio conta de onde a nova começou");
        assert_eq!(1 + std::iter::from_fn(|| d.next()).count(), n);
    }

    #[test]
    fn a_crossfade_can_end_where_the_sound_does() {
        let n = to_samples(1000) as usize;
        let mut song = vec![0.5; n];
        song.extend(vec![0.0; n]);
        let mut d = deck(whole(&song));
        prepare(&d, &vec![0.5; n], to_samples(200));
        d.shared.next.lock().unwrap().as_mut().unwrap().cut_ms = 1000;
        let heard: Vec<f32> = std::iter::from_fn(|| d.next()).collect();
        assert_eq!(heard.len(), 2 * n - to_samples(200) as usize);
        assert!(heard.iter().all(|s| *s > 0.4), "nenhum buraco");
    }

    #[test]
    fn a_crossfade_never_takes_more_than_half_of_a_short_track() {
        let mut d = deck(whole(&[0.5; 4096]));
        d.track.total.store(4096, Ordering::Release);
        prepare(&d, &[0.5; 1024], 100_000);
        assert_eq!(std::iter::from_fn(|| d.next()).count(), 4096 + 1024 - 512);
    }

    #[test]
    fn the_prepared_track_follows_without_a_single_silent_sample() {
        let mut d = deck(whole(&[0.1, 0.2, 0.3, 0.4]));
        prepare(&d, &[0.5, 0.6], 0);
        let heard: Vec<f32> = std::iter::from_fn(|| d.next()).collect();
        assert_eq!(heard, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        let s = d.shared.switched.lock().unwrap().take().expect("avisou a troca");
        assert_eq!((s.id, s.generation, s.heard_ms), (7, 1, to_ms(4)));
        assert_eq!(s.current.path, Path::new("b"));
        // O relógio é o da nova; o total ouvido soma as duas.
        assert_eq!(d.shared.samples.lock().unwrap().load(Ordering::Relaxed), 2);
        assert_eq!(d.shared.heard.load(Ordering::Relaxed), 6);
        assert!(s.current.done.load(Ordering::Relaxed), "a nova também acabou");
    }

    #[test]
    fn a_pending_seek_keeps_the_prepared_track_for_later() {
        let mut d = deck(whole(&[0.1, 0.2]));
        prepare(&d, &[0.5, 0.6], 0);
        d.shared.restart_clock(30_000);
        assert_eq!(std::iter::from_fn(|| d.next()).count(), 2);
        assert!(d.shared.next.lock().unwrap().is_some() && d.shared.switched.lock().unwrap().is_none());
        assert_eq!(d.shared.position_ms(), 30_000);
    }

    #[test]
    fn underrun_is_silence_and_does_not_move_the_clock() {
        let (tx, rx) = sync_channel(4);
        let mut s = deck(rx);
        for _ in 0..128 {
            assert_eq!(s.next(), Some(0.0));
        }
        assert_eq!(s.track.clock.load(Ordering::Relaxed), 0);
        tx.send(vec![0.5, -0.5]).unwrap();
        assert_eq!((s.next(), s.next()), (Some(0.5), Some(-0.5)), "alinhado ao quadro");
        assert_eq!(s.track.clock.load(Ordering::Relaxed), 2);
        drop(tx);
        assert_eq!(s.next(), None);
        assert!(s.track.done.load(Ordering::Relaxed));
    }

    #[test]
    fn clock_adds_start_and_ignores_the_discarded_source() {
        let shared = Shared::default();
        let old = shared.restart_clock(0);
        old.store(96_000, Ordering::Relaxed);
        assert_eq!(shared.position_ms(), 1000);
        shared.restart_clock(30_000);
        old.fetch_add(96_000, Ordering::Relaxed);
        assert_eq!(shared.position_ms(), 30_000);
    }

    /// Precisa do ffmpeg no PATH: `cargo test -- --ignored decodes`.
    #[test]
    #[ignore]
    fn decodes_and_reports_failures() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("a.wav");
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=2"])
            .arg(&wav)
            .status()
            .unwrap();
        assert!(ok.success());
        let count = |path: &Path, from| {
            let s = FfmpegSource::spawn(Path::new("ffmpeg"), path, from, Arc::default(), CHUNKS).unwrap();
            let total: usize = s.rx.iter().map(|c| c.len()).sum();
            std::thread::sleep(Duration::from_millis(50));
            assert_eq!(s.length(), Some(total as u64), "o tamanho anunciado é o entregue");
            (total as u32 / CHANNELS as u32, s.error.lock().unwrap().clone())
        };
        assert_eq!(count(&wav, 0), (2 * RATE, None));
        assert_eq!(count(&wav, 1500), (RATE / 2, None));
        let junk = dir.path().join("b.mp3");
        std::fs::write(&junk, "isto não é áudio").unwrap();
        let (n, err) = count(&junk, 0);
        assert!(n == 0 && err.is_some());
    }

    /// O caminho inteiro com ffmpeg de verdade: medir, segurar o começo,
    /// normalizar e equalizar. `cargo test -- --ignored shapes`.
    #[test]
    #[ignore]
    fn shapes_what_ffmpeg_decodes() {
        use crate::music::sound::{BANDS, Level};
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("a.wav");
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=60:duration=2"])
            .args(["-af", "volume=2", "-ac", "2"])
            .arg(&wav)
            .status()
            .unwrap();
        assert!(ok.success());
        let store = loudness::Store::new("ffmpeg".into(), dir.path().join("l.json"));
        let peak = |live: Live| {
            let shared = Arc::new(Shared::default());
            *shared.sound.lock().unwrap() = live;
            if live.level.is_some() {
                store.measure(&wav);
            }
            let mut s = FfmpegSource::spawn(Path::new("ffmpeg"), &wav, 0, Arc::default(), CHUNKS).unwrap();
            s.shape = Some(Shaping::new(shared.clone(), store.slot(&wav)));
            let mut s = Deck::new(s, shared, 1);
            let mut heard = Vec::new();
            while let Some(v) = s.next() {
                heard.push(v);
            }
            // O silêncio de espera fica de fora: interessa o meio do tom.
            let sound: Vec<f32> = heard.into_iter().skip_while(|v| *v == 0.0).collect();
            sound[sound.len() / 2..].iter().fold(0.0f32, |m, v| m.max(v.abs()))
        };
        let plain = peak(Live::default());
        let mut eq = [0.0; BANDS];
        eq[0] = -12.0;
        let cut = peak(Live { eq: Some(eq), ..Default::default() });
        assert!(cut < plain * 0.45 && cut > plain * 0.15, "{plain} -> {cut}");
        let quiet = peak(Live { level: Some(Level::Quiet), ..Default::default() });
        let loud = peak(Live { level: Some(Level::Loud), ..Default::default() });
        let l = store.slot(&wav).value.wait().expect("mediu");
        let expected = |level: Level| plain * 10f32.powf(level.gain_db(l) / 20.0);
        assert!((quiet - expected(Level::Quiet)).abs() < 0.01, "{quiet} {l:?}");
        assert!((loud - expected(Level::Loud).min(0.99)).abs() < 0.02, "{loud} {l:?}");
        assert!(loud > quiet * 1.5);
    }
}
