//! Clipe da música: a imagem. O som do clipe sai pelo player de sempre, que toca
//! qualquer arquivo; aqui só se escolhe o quadro que combina com o relógio dele.
//!
//! Nada aqui acessa a rede: o ffmpeg só pode abrir arquivos do disco.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use egui::ColorImage;

pub const EXTENSIONS: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov", "avi"];
/// Tamanhos em que o vídeo é decodificado. Usa-se o menor que cobre a tela: converter
/// e enviar pixels que ninguém vê é a maior parte do custo.
///
/// Decodificar na placa de vídeo foi medido e não compensou: abrir o dispositivo
/// atrasa o primeiro quadro em cerca de 1 s, e trazer os quadros de volta gasta o que
/// se economizou.
const SIZES: [(u32, u32); 3] = [(640, 360), (960, 540), (1280, 720)];
const LARGEST: usize = SIZES.len() - 1;
/// Quanto a janela precisa ficar no novo tamanho antes de o vídeo acompanhar.
const SETTLE: Duration = Duration::from_millis(400);
/// Ao arrastar a barra, distância que já pede outro quadro. Menor que a folga de
/// `jumped_back`: ao soltar, o vídeo aberto no arraste serve.
const SCRUB_STEP_MS: u64 = 40;
/// Quadros prontos à espera (~3,7 MB cada em 720p).
const AHEAD: usize = 6;
/// Mais atrasado que isto, recomeçar do ponto certo é mais rápido que alcançar.
/// Acontece ao avançar a música e ao voltar de uma janela minimizada.
const TOO_LATE_MS: u64 = 1500;
/// Tempo para o ffmpeg abrir o arquivo antes de alguém o considerar atrasado.
const PATIENCE: Duration = Duration::from_secs(3);
/// Faixa e clipe com duração quase igual são a mesma gravação.
const SAME_LENGTH_MS: u64 = 1500;

/// Um vídeo conferido, pronto para tocar.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub(super) fps: (u32, u32),
}

impl Clip {
    #[cfg(test)]
    pub fn fake(path: &str, duration_ms: u64) -> Self {
        Clip { path: path.into(), duration_ms, fps: (30, 1) }
    }

    /// Se dá para trocar entre música e clipe sem perder o ponto.
    pub fn matches(&self, track_ms: u64) -> bool {
        track_ms > 0 && self.duration_ms.abs_diff(track_ms) <= SAME_LENGTH_MS
    }
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    NoVideo,
    NoAudio,
    Unreadable,
}

fn command(ffmpeg: &Path) -> Command {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin"]).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// O app instala o ffmpeg, mas não o ffprobe: os dados saem do cabeçalho.
pub fn probe(ffmpeg: &Path, path: &Path) -> Result<Clip, Refused> {
    let out = command(ffmpeg)
        .args(["-protocol_whitelist", "file", "-i"])
        .arg(path)
        .output()
        .map_err(|_| Refused::Unreadable)?;
    parse_probe(&String::from_utf8_lossy(&out.stderr), path)
}

fn parse_probe(text: &str, path: &Path) -> Result<Clip, Refused> {
    let duration_ms = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("Duration: "))
        .and_then(|l| parse_clock(l.split(',').next()?))
        .ok_or(Refused::Unreadable)?;
    let streams = || text.lines().filter(|l| l.trim_start().starts_with("Stream #"));
    // A capa embutida também aparece como vídeo.
    let video = streams()
        .find(|l| l.contains(": Video:") && !l.contains("(attached pic)"))
        .ok_or(Refused::NoVideo)?;
    if !streams().any(|l| l.contains(": Audio:")) {
        return Err(Refused::NoAudio);
    }
    let fps = video
        .split(',')
        .find_map(|p| p.trim().strip_suffix(" fps")?.parse::<f64>().ok())
        .unwrap_or(30.0);
    Ok(Clip { path: path.to_path_buf(), duration_ms, fps: frame_rate(fps) })
}

/// "00:03:25.48" em milissegundos.
fn parse_clock(s: &str) -> Option<u64> {
    let mut parts = s.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(((h * 3600.0 + m * 60.0 + s) * 1000.0).round() as u64)
}

/// Taxa exata a partir da arredondada que o ffmpeg mostra (23.98 = 24000/1001).
/// Acima de 30 cai pela metade: em 720p a diferença mal se vê e o custo dobra.
fn frame_rate(shown: f64) -> (u32, u32) {
    let mut fps = if shown.is_finite() && shown >= 1.0 { shown } else { 30.0 };
    while fps > 31.0 {
        fps /= 2.0;
    }
    let whole = fps.round();
    if (fps - whole * 1000.0 / 1001.0).abs() < 0.006 {
        (whole as u32 * 1000, 1001)
    } else {
        ((fps * 1000.0).round() as u32, 1000)
    }
}

struct Frame {
    at_ms: u64,
    image: ColorImage,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub shown: u32,
    /// Quadros que passaram da hora sem chegar à tela.
    pub skipped: u32,
    pub restarts: u32,
}

/// Decodifica um clipe acompanhando o relógio do áudio. Descartar encerra o ffmpeg.
pub struct ClipVideo {
    ffmpeg: PathBuf,
    clip: Clip,
    wake: egui::Context,
    rx: Option<Receiver<Frame>>,
    next: Option<Frame>,
    start_ms: u64,
    shown_ms: Option<u64>,
    born: Instant,
    size: usize,
    resizing: Option<(usize, Instant)>,
    pub stats: Stats,
}

impl ClipVideo {
    pub fn new(ffmpeg: PathBuf, clip: Clip, at_ms: u64, shown: egui::Vec2, wake: &egui::Context) -> Self {
        let mut v = ClipVideo {
            ffmpeg,
            clip,
            wake: wake.clone(),
            rx: None,
            next: None,
            start_ms: 0,
            shown_ms: None,
            born: Instant::now(),
            size: size_for(shown),
            resizing: None,
            stats: Stats::default(),
        };
        v.restart(at_ms);
        v
    }

    pub fn path(&self) -> &Path {
        &self.clip.path
    }

    fn restart(&mut self, at_ms: u64) {
        self.rx = None; // solta o ffmpeg anterior antes de abrir outro
        self.next = None;
        self.start_ms = at_ms;
        self.shown_ms = None;
        self.born = Instant::now();
        match spawn(&self.ffmpeg, &self.clip, SIZES[self.size], at_ms, self.wake.clone()) {
            Ok(rx) => self.rx = Some(rx),
            Err(e) => crate::applog::error(&format!("clipe: {e}")),
        }
    }

    /// Acompanha o tamanho da imagem na tela, em pixels de verdade. Espera a janela
    /// parar: cada troca abre o vídeo de novo.
    pub fn fit(&mut self, shown: egui::Vec2, pos_ms: u64) {
        let want = size_for(shown);
        if want == self.size {
            self.resizing = None;
            return;
        }
        match self.resizing {
            Some((size, since)) if size == want => {
                if since.elapsed() >= SETTLE {
                    self.resizing = None;
                    self.size = want;
                    self.restart(pos_ms);
                }
            }
            _ => self.resizing = Some((want, Instant::now())),
        }
        self.wake.request_repaint_after(SETTLE);
    }

    /// O quadro do ponto sob o dedo, enquanto a barra é arrastada. Um de cada vez:
    /// abrir outro vídeo a cada pixel nunca mostraria nenhum.
    pub fn scrub(&mut self, to_ms: u64) -> Option<ColorImage> {
        if self.shown_ms.is_none() {
            match self.rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(f)) => {
                    self.shown_ms = Some(f.at_ms);
                    self.stats.shown += 1;
                    return Some(f.image);
                }
                Some(Err(TryRecvError::Empty)) if self.born.elapsed() < PATIENCE => return None,
                _ => {}
            }
        }
        if to_ms.abs_diff(self.shown_ms.unwrap_or(self.start_ms)) > SCRUB_STEP_MS {
            self.restart(to_ms);
        }
        None
    }

    /// O quadro novo para `pos_ms`, ou `None` se o que está na tela ainda vale.
    pub fn advance(&mut self, pos_ms: u64) -> Option<ColorImage> {
        if self.jumped_back(pos_ms) {
            self.stats.restarts += 1;
            self.restart(pos_ms);
        }
        let mut due: Option<Frame> = None;
        let mut ended = self.rx.is_none();
        loop {
            if self.next.is_none() {
                match self.rx.as_ref().map(|rx| rx.try_recv()) {
                    Some(Ok(f)) => self.next = Some(f),
                    Some(Err(TryRecvError::Empty)) => break,
                    Some(Err(TryRecvError::Disconnected)) | None => {
                        ended = true;
                        break;
                    }
                }
            }
            if self.next.as_ref().is_none_or(|f| f.at_ms > pos_ms) {
                break;
            }
            if due.is_some() {
                self.stats.skipped += 1;
            }
            due = self.next.take();
        }
        let newest = due.as_ref().map(|f| f.at_ms).or(self.shown_ms);
        // Vídeo mais curto que o som: fica no último quadro.
        if !ended && self.next.is_none() && self.behind(newest, pos_ms) {
            self.stats.restarts += 1;
            self.restart(pos_ms);
            // O que sobrou do trecho antigo não vai para a tela, nem conta como
            // atraso: contaria, e recomeçaria outra vez.
            return None;
        }
        let f = due?;
        self.shown_ms = Some(f.at_ms);
        self.stats.shown += 1;
        Some(f.image)
    }

    fn jumped_back(&self, pos_ms: u64) -> bool {
        // Folga de um quadro: o relógio arredonda.
        pos_ms + 50 < self.shown_ms.unwrap_or(self.start_ms)
    }

    fn behind(&self, newest: Option<u64>, pos_ms: u64) -> bool {
        match newest {
            Some(at) => pos_ms > at + TOO_LATE_MS,
            // Sem quadro ainda: ou o relógio andou mais que o tempo, e foi um salto, ou
            // o ffmpeg demorou demais.
            None => {
                let waited = self.born.elapsed();
                let late = pos_ms.saturating_sub(self.start_ms + TOO_LATE_MS);
                late > 0 && (waited > PATIENCE || late > waited.as_millis() as u64)
            }
        }
    }

    /// Quando vale a pena desenhar de novo.
    pub fn next_in(&self, pos_ms: u64) -> Duration {
        let ms = self.next.as_ref().map_or(10, |f| f.at_ms.saturating_sub(pos_ms));
        Duration::from_millis(ms.clamp(1, 50))
    }
}

/// O menor tamanho que cobre `shown`. Uma sobra de até 5% não se nota.
fn size_for(shown: egui::Vec2) -> usize {
    let covers = |(w, h): &(u32, u32)| *w as f32 >= shown.x * 0.95 && *h as f32 >= shown.y * 0.95;
    SIZES.iter().position(covers).unwrap_or(LARGEST)
}

fn spawn(
    ffmpeg: &Path,
    clip: &Clip,
    (max_w, max_h): (u32, u32),
    from_ms: u64,
    wake: egui::Context,
) -> std::io::Result<Receiver<Frame>> {
    let (num, den) = clip.fps;
    let mut cmd = command(ffmpeg);
    cmd.args(["-loglevel", "quiet", "-protocol_whitelist", "file"]);
    if from_ms > 0 {
        cmd.args(["-ss", &format!("{:.3}", from_ms as f64 / 1000.0)]);
    }
    let filter = format!(
        "fps={num}/{den}:start_time=0,\
         scale='min({max_w},iw)':'min({max_h},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2"
    );
    // PPM leva o tamanho em cada quadro: vídeo de celular girado chega certo.
    cmd.arg("-i").arg(&clip.path).args(["-map", "0:V:0", "-an", "-sn", "-vf", &filter]);
    cmd.args(["-f", "image2pipe", "-c:v", "ppm", "pipe:1"]);
    // Sem stderr: ninguém o leria, e um cano cheio trava o ffmpeg.
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let (tx, rx) = sync_channel(AHEAD);
    let out = child.stdout.take().expect("stdout pedido acima");
    std::thread::Builder::new().name("lumen-clip".into()).spawn(move || {
        let at = |n: u64| from_ms + n * 1000 * den as u64 / num as u64;
        pump(BufReader::with_capacity(1 << 20, out), &tx, at, &wake);
        child.kill().ok();
        child.wait().ok();
    })?;
    Ok(rx)
}

fn pump(mut out: impl BufRead, tx: &SyncSender<Frame>, at: impl Fn(u64) -> u64, wake: &egui::Context) {
    let mut n = 0;
    while let Some(image) = read_ppm(&mut out) {
        if tx.send(Frame { at_ms: at(n), image }).is_err() {
            return;
        }
        // Pausado, ninguém redesenharia sozinho para mostrar o primeiro quadro.
        if n == 0 {
            wake.request_repaint();
        }
        n += 1;
    }
}

fn read_ppm(r: &mut impl BufRead) -> Option<ColorImage> {
    let mut head = [0usize; 3];
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    if line.trim() != "P6" {
        return None;
    }
    let mut have = 0;
    while have < 3 {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        for v in line.split_whitespace() {
            *head.get_mut(have)? = v.parse().ok()?;
            have += 1;
        }
    }
    let [w, h, _] = head;
    let (max_w, max_h) = SIZES[LARGEST];
    if w == 0 || h == 0 || w > max_w as usize || h > max_h as usize {
        return None;
    }
    let mut rgb = vec![0u8; w * h * 3];
    r.read_exact(&mut rgb).ok()?;
    Some(ColorImage::from_rgb([w, h], &rgb))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(at_ms: u64) -> Frame {
        Frame { at_ms, image: ColorImage::filled([2, 2], egui::Color32::RED) }
    }

    /// Sem ffmpeg: os quadros vêm do teste.
    fn video(start_ms: u64) -> (SyncSender<Frame>, ClipVideo) {
        let (tx, rx) = sync_channel(64);
        let v = ClipVideo {
            ffmpeg: "/nao/existe/ffmpeg".into(),
            clip: Clip::fake("x.mp4", 60_000),
            wake: egui::Context::default(),
            rx: Some(rx),
            next: None,
            start_ms,
            shown_ms: None,
            born: Instant::now(),
            size: LARGEST,
            resizing: None,
            stats: Stats::default(),
        };
        (tx, v)
    }

    #[test]
    fn shows_the_frame_of_the_clock_and_skips_the_late_ones() {
        let (tx, mut v) = video(0);
        for at in [0, 33, 66, 100] {
            tx.send(frame(at)).unwrap();
        }
        assert!(v.advance(0).is_some());
        assert!(v.advance(20).is_none(), "o quadro da tela ainda vale");
        assert_eq!(v.next_in(20), Duration::from_millis(13));
        assert!(v.advance(70).is_some());
        assert_eq!((v.shown_ms, v.stats.shown, v.stats.skipped), (Some(66), 2, 1));
    }

    #[test]
    fn restarts_on_jumps_but_not_when_the_video_ends_first() {
        let (tx, mut v) = video(10_000);
        tx.send(frame(10_000)).unwrap();
        v.advance(10_000);
        v.advance(10_900);
        assert_eq!(v.stats.restarts, 0, "um engasgo curto se resolve sozinho");
        v.advance(30_000);
        assert_eq!((v.stats.restarts, v.start_ms), (1, 30_000));

        let (tx, mut v) = video(10_000);
        tx.send(frame(10_000)).unwrap();
        tx.send(frame(10_033)).unwrap();
        v.advance(10_000);
        assert!(v.advance(30_000).is_none(), "quadro do trecho antigo");
        assert_eq!((v.stats.restarts, v.shown_ms), (1, None));

        let (tx, mut v) = video(10_000);
        tx.send(frame(10_000)).unwrap();
        v.advance(10_000);
        v.advance(4_000);
        assert_eq!((v.stats.restarts, v.start_ms), (1, 4_000));

        let (tx, mut v) = video(0);
        tx.send(frame(0)).unwrap();
        drop(tx);
        v.advance(0);
        v.advance(50_000);
        assert_eq!(v.stats.restarts, 0);
    }

    #[test]
    fn scrubbing_waits_for_one_picture_before_asking_for_another() {
        let (tx, mut v) = video(10_000);
        assert!(v.scrub(20_000).is_none());
        assert_eq!(v.start_ms, 10_000, "ainda esperando o primeiro quadro");
        tx.send(frame(10_000)).unwrap();
        assert!(v.scrub(20_000).is_some());
        v.scrub(10_020);
        assert_eq!(v.start_ms, 10_000);
        v.scrub(20_000);
        assert_eq!((v.start_ms, v.shown_ms), (20_000, None));

        // Soltar longe do que estava abrindo não espera por ele.
        let (_tx, mut v) = video(10_000);
        v.advance(11_000);
        assert_eq!(v.stats.restarts, 0);
        v.advance(40_000);
        assert_eq!((v.stats.restarts, v.start_ms), (1, 40_000));
    }

    #[test]
    fn decodes_the_smallest_size_that_covers_the_screen() {
        let s = |w, h| SIZES[size_for(egui::vec2(w, h))];
        assert_eq!(s(612.0, 344.0), (640, 360));
        assert_eq!(s(660.0, 371.0), (640, 360));
        assert_eq!(s(1000.0, 562.0), (960, 540));
        assert_eq!(s(394.0, 700.0), (1280, 720), "em pé, manda a altura");
        assert_eq!(s(2560.0, 1440.0), (1280, 720));
    }

    #[test]
    fn reads_what_ffmpeg_says_about_the_file() {
        let text = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:03:25.48, start: 0.000000, bitrate: 1 kb/s\n  \
            Stream #0:0(und): Video: h264 (High), yuv420p(tv, bt709), 1920x1080 [SAR 1:1 DAR 16:9], 23.98 fps, 23.98 tbr\n  \
            Stream #0:1(und): Audio: aac (LC), 44100 Hz, stereo\n";
        let c = parse_probe(text, Path::new("a.mp4")).unwrap();
        assert_eq!((c.duration_ms, c.fps), (205_480, (24_000, 1001)));
        assert!(c.matches(205_000) && !c.matches(190_000) && !c.matches(0));
        let mute = text.replace(": Audio:", ": Data:");
        assert_eq!(parse_probe(&mute, Path::new("a")), Err(Refused::NoAudio));
        let song = text.replace("23.98 tbr", "90k tbn (attached pic)");
        assert_eq!(parse_probe(&song, Path::new("a")), Err(Refused::NoVideo));
        assert_eq!(parse_probe("Invalid data", Path::new("a")), Err(Refused::Unreadable));
    }

    #[test]
    fn frame_rates_are_exact_and_at_most_30() {
        assert_eq!(frame_rate(29.97), (30_000, 1001));
        assert_eq!(frame_rate(59.94), (30_000, 1001));
        assert_eq!(frame_rate(25.0), (25_000, 1000));
        assert_eq!(frame_rate(50.0), (25_000, 1000));
        assert_eq!(frame_rate(24.0), (24_000, 1000));
        assert_eq!(frame_rate(f64::NAN), (30_000, 1000));
    }

    /// Precisa do ffmpeg no PATH: `cargo test -- --ignored clip`.
    /// Cada segundo do vídeo tem um cinza próprio: dá para ler na imagem em que
    /// ponto ela está e comparar com o relógio.
    #[test]
    #[ignore]
    fn real_clip_follows_the_clock() {
        let ffmpeg = Path::new("ffmpeg");
        let dir = tempfile::tempdir().unwrap();
        let mp4 = dir.path().join("clipe ação.mp4");
        let ok = command(ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("color=black:s=1920x1080:r=30000/1001:d=12,format=gray,geq=lum='20+18*floor(T)'")
            .args(["-f", "lavfi", "-i", "sine=duration=12", "-pix_fmt", "yuv420p", "-preset", "ultrafast"])
            .arg(&mp4)
            .status()
            .unwrap();
        assert!(ok.success());
        let c = probe(ffmpeg, &mp4).unwrap();
        assert_eq!(c.fps, (30_000, 1001));
        assert!(c.duration_ms.abs_diff(12_000) < 100, "{c:?}");

        let mut v = ClipVideo::new(ffmpeg.into(), c, 0, egui::vec2(1280.0, 720.0), &egui::Context::default());
        let mut grays = Vec::new();
        // Início, adiante, para trás e em volta de uma troca de segundo.
        for pos in [500, 7_500, 2_500, 9_050, 8_950] {
            let since = Instant::now();
            let mut last = None;
            // Pausado num ponto: a imagem tem de parar no quadro dele.
            while since.elapsed() < Duration::from_millis(1500) {
                last = v.advance(pos).or(last);
                std::thread::sleep(Duration::from_millis(5));
            }
            let img = last.unwrap_or_else(|| panic!("sem quadro em {pos}"));
            assert_eq!(img.resolution(), [1280, 720]);
            grays.push(img.pixels()[img.pixels().len() / 2].r() as i32);
        }
        let expected = [0, 7, 2, 9, 8].map(|second| 20 + 18 * second);
        for (got, want) in grays.iter().zip(expected) {
            assert!((got - want).abs() <= 6, "{grays:?} x {expected:?}");
        }
        // Arrastar mostra o quadro do ponto, e soltar ali aproveita o vídeo já aberto.
        let mut gray = None;
        let since = Instant::now();
        while gray.is_none() && since.elapsed() < Duration::from_secs(5) {
            gray = v.scrub(5_500).map(|i| i.pixels()[0].r() as i32);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!((gray.unwrap() - 110).abs() <= 6, "{gray:?}");
        let before = v.stats.restarts;
        assert!(v.advance(5_520).is_none());
        assert_eq!(v.stats.restarts, before);
        // Janela menor: depois de assentar, os quadros vêm menores.
        v.fit(egui::vec2(612.0, 344.0), 5_520);
        std::thread::sleep(SETTLE);
        v.fit(egui::vec2(612.0, 344.0), 5_520);
        let since = Instant::now();
        let mut small = None;
        while small.is_none() && since.elapsed() < Duration::from_secs(5) {
            small = v.advance(5_520);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(small.unwrap().resolution(), [640, 360]);
        assert!(probe(ffmpeg, &dir.path().join("nada.mp4")) == Err(Refused::Unreadable));
    }
}
