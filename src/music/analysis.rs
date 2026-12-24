//! O que o som de uma música diz: batidas por minuto, tom, energia, onde ela começa
//! e acaba de verdade e até que frequência o arquivo guarda. Tudo no computador.

use std::path::Path;
use std::process::{Command, Stdio};

use rustfft::{FftPlanner, num_complex::Complex};
use stratum_dsp::{AnalysisConfig, analyze_audio};

pub const RATE: u32 = 44_100;
/// Mais que isto é set ou disco inteiro: o começo basta, e a memória agradece.
const MAX_SECS: u32 = 480;
/// Abaixo disto (uns -50 dB) é silêncio.
const SILENCE: f32 = 0.003;
const WINDOW: usize = 2048;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// 0 = não deu para medir.
    pub bpm: f32,
    /// Na notação dos DJs, de `1A` a `12B`; vazio = não deu para medir.
    pub key: String,
    /// De 0 (calma) a 100 (agitada).
    pub energy: i64,
    /// Onde o som começa e onde acaba. `end_ms` 0 = não se sabe.
    pub start_ms: i64,
    pub end_ms: i64,
    /// Até onde vão os agudos: arquivo comprimido demais perde os mais altos.
    pub cutoff_hz: i64,
}

/// O som em um canal, na taxa pedida.
pub fn decode(ffmpeg: &Path, path: &Path, rate: u32, max_secs: u32) -> Option<Vec<f32>> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]).arg(path);
    cmd.args(["-map", "0:a:0", "-t", &max_secs.to_string(), "-ac", "1", "-ar", &rate.to_string(), "-f", "f32le", "-"]);
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Sem janela, e atrás de tudo o que a pessoa estiver fazendo.
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let raw = cmd.output().ok()?.stdout;
    let samples: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (samples.len() > rate as usize).then_some(samples)
}

pub fn analyze(ffmpeg: &Path, path: &Path) -> Option<Sound> {
    let x = decode(ffmpeg, path, RATE, MAX_SECS)?;
    Some(measure(&x))
}

pub fn measure(x: &[f32]) -> Sound {
    let mut s = Sound::default();
    if let Ok(r) = analyze_audio(x, RATE, &AnalysisConfig::default()) {
        s.bpm = fold_bpm(r.bpm);
        s.key = r.key.map(|k| k.alphanumeric()).unwrap_or_default();
    }
    let (start, end) = edges(x);
    s.start_ms = start;
    // Cortada no limite, não se viu o final.
    s.end_ms = if x.len() + RATE as usize >= (MAX_SECS * RATE) as usize { 0 } else { end };
    let (energy, cutoff) = texture(x);
    s.energy = energy;
    s.cutoff_hz = cutoff;
    s
}

/// O engano comum é contar a metade ou o dobro das batidas.
fn fold_bpm(bpm: f32) -> f32 {
    match bpm {
        b if b <= 0.0 || !b.is_finite() => 0.0,
        b if b < 65.0 => b * 2.0,
        b if b > 176.0 => b / 2.0,
        b => b,
    }
}

/// O primeiro e o último instante com som, com uma pequena folga.
fn edges(x: &[f32]) -> (i64, i64) {
    const STEP: usize = RATE as usize / 100;
    let loud = |w: &[f32]| (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt() > SILENCE;
    let mut windows = x.chunks(STEP);
    let Some(first) = windows.position(loud) else { return (0, 0) };
    let last = x.chunks(STEP).rposition(loud).unwrap_or(first);
    let total = (x.len() as i64) * 1000 / RATE as i64;
    ((first as i64 * 10 - 40).max(0), ((last as i64 + 1) * 10 + 150).min(total))
}

/// Energia e último agudo, pelo espectro.
fn texture(x: &[f32]) -> (i64, i64) {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let half = WINDOW / 2;
    let shape: Vec<f32> =
        (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect();
    let mut before = vec![0.0f32; half];
    let mut mean = vec![0.0f64; half];
    let mut buf = vec![Complex::default(); WINDOW];
    let mut frames: Vec<(f32, f32, f32)> = Vec::new();
    for w in x.chunks_exact(WINDOW) {
        let power = w.iter().map(|s| s * s).sum::<f32>() / WINDOW as f32;
        for (b, (s, h)) in buf.iter_mut().zip(w.iter().zip(&shape)) {
            *b = Complex::new(s * h, 0.0);
        }
        fft.process(&mut buf);
        let (mut change, mut high, mut all) = (0.0, 0.0, 1e-9);
        for i in 1..half {
            let m = buf[i].norm();
            mean[i] += (m * m) as f64;
            let l = (1.0 + m).ln();
            change += (l - before[i]).max(0.0);
            before[i] = l;
            all += m;
            // Acima de 3 kHz: pratos, chiado, voz aberta.
            if i as f32 * RATE as f32 / WINDOW as f32 > 3000.0 {
                high += m;
            }
        }
        frames.push((power, change / half as f32, high / all));
    }
    // Pausas e introduções não dizem como a música é: só os 70% mais fortes contam.
    frames.sort_by(|a, b| b.0.total_cmp(&a.0));
    frames.truncate((frames.len() * 7 / 10).max(1));
    let n = frames.len().max(1) as f32;
    let avg = |f: fn(&(f32, f32, f32)) -> f32| frames.iter().map(f).sum::<f32>() / n;
    let db = 10.0 * avg(|f| f.0).max(1e-9).log10();
    let scale = |v: f32, lo: f32, hi: f32| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let energy = 0.45 * scale(db, -26.0, -9.0) + 0.35 * scale(avg(|f| f.1), 0.04, 0.32) + 0.2 * scale(avg(|f| f.2), 0.1, 0.5);

    // O último trecho com som de verdade: 75 dB abaixo do mais forte já é o vazio
    // que a compressão deixa.
    let peak = mean.iter().copied().fold(1e-12, f64::max);
    let floor = peak * 10f64.powf(-7.5);
    let top = mean.windows(4).rposition(|w| w.iter().sum::<f64>() / 4.0 > floor).unwrap_or(0) + 2;
    ((energy * 100.0).round() as i64, top as i64 * RATE as i64 / WINDOW as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, hz: f32, amp: f32) -> Vec<f32> {
        let step = std::f64::consts::TAU * hz as f64 / RATE as f64;
        (0..(secs * RATE as f32) as usize).map(|i| amp * (step * i as f64).sin() as f32).collect()
    }

    #[test]
    fn silence_around_the_song_is_found() {
        let mut x = vec![0.0; RATE as usize * 2];
        x.extend(tone(5.0, 440.0, 0.3));
        x.extend(vec![0.0; RATE as usize * 3]);
        let (a, b) = edges(&x);
        assert!((1900..=2000).contains(&a) && (7000..=7300).contains(&b), "{a} {b}");
        assert_eq!(edges(&vec![0.0; RATE as usize]), (0, 0));
    }

    #[test]
    fn half_and_double_tempo_are_folded() {
        assert_eq!((fold_bpm(50.0), fold_bpm(90.0), fold_bpm(240.0), fold_bpm(0.0)), (100.0, 90.0, 120.0, 0.0));
    }

    #[test]
    fn a_click_track_gives_its_tempo_and_a_loud_one_more_energy() {
        let click = |amp: f32| -> Vec<f32> {
            // 120 por minuto.
            (0..RATE as usize * 20).map(|i| if i % 22_050 < 600 { amp * if i % 2 == 0 { 1.0 } else { -1.0 } } else { 0.0 }).collect()
        };
        let a = measure(&click(0.8));
        assert!((a.bpm - 120.0).abs() < 1.5, "{}", a.bpm);
        assert!(measure(&click(0.02)).energy < a.energy);
    }

    #[test]
    fn the_cutoff_follows_the_highest_sound() {
        let low: Vec<f32> = tone(3.0, 500.0, 0.3).iter().zip(tone(3.0, 9000.0, 0.1)).map(|(a, b)| a + b).collect();
        let c = texture(&low).1;
        assert!((8800..=9400).contains(&c), "{c}");
    }

    /// `VOLUMEN_AUDIO` = arquivo com um caminho por linha; imprime o que mediu.
    #[test]
    #[ignore]
    fn measures_real_songs() {
        let list = std::fs::read_to_string(std::env::var("VOLUMEN_AUDIO").unwrap()).unwrap();
        let ffmpeg = std::env::var("VOLUMEN_FFMPEG").unwrap();
        let work = std::sync::Mutex::new(list.lines().map(str::to_string).collect::<Vec<_>>().into_iter());
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    loop {
                        let Some(l) = work.lock().unwrap().next() else { break };
                        let (path, name) = l.split_once('\t').unwrap_or((&l, &l));
                        println!("{:?} | {name}", analyze(Path::new(&ffmpeg), Path::new(path)));
                    }
                });
            }
        });
    }
}
