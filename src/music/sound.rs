//! Controles de volume: equalizador de seis faixas e normalização. O som passa
//! por aqui depois do ffmpeg e antes do dispositivo, então mexer num controle
//! vale na hora, sem reiniciar a música.

use serde::{Deserialize, Serialize};

use super::loudness::Loudness;

pub const BANDS: usize = 6;
pub const FREQUENCIES: [f32; BANDS] = [60.0, 150.0, 400.0, 1000.0, 2400.0, 15000.0];
pub const LABELS: [&str; BANDS] = ["60Hz", "150Hz", "400Hz", "1kHz", "2.4kHz", "15kHz"];
pub const RANGE_DB: f32 = 12.0;

/// Volume médio que a normalização persegue (os mesmos três do Spotify).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Quiet,
    #[default]
    Normal,
    Loud,
}

impl Level {
    pub fn target_lufs(self) -> f32 {
        match self {
            Level::Quiet => -19.0,
            Level::Normal => -14.0,
            Level::Loud => -11.0,
        }
    }

    /// Ganho em dB para uma música medida. Fora do "alto", só aumenta o quanto
    /// couber abaixo do pico: música baixa não é empurrada contra o teto.
    pub fn gain_db(self, l: Loudness) -> f32 {
        let mut gain = self.target_lufs() - l.lufs;
        if self != Level::Loud && gain > 0.0 {
            gain = gain.min((-1.0 - l.peak_db).max(0.0));
        }
        gain.clamp(-24.0, 24.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub gains: [f32; BANDS],
}

/// O que fica salvo na configuração.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub normalize: bool,
    pub level: Level,
    pub eq_on: bool,
    pub gains: [f32; BANDS],
    pub presets: Vec<Preset>,
    /// Segundos de uma música entrando por cima da outra; 0 desliga.
    pub crossfade_secs: u8,
    /// Pula o silêncio entre as músicas e escolhe quanto misturar.
    pub smart: bool,
}

pub const MAX_CROSSFADE_SECS: u8 = 12;

/// O que a saída de áudio precisa saber agora.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    pub eq: Option<[f32; BANDS]>,
    pub level: Option<Level>,
    /// Segundos de crossfade; 0 emenda sem misturar.
    pub crossfade: u8,
    pub smart: bool,
}

impl Settings {
    pub fn live(&self) -> Live {
        Live {
            eq: self.eq_on.then(|| self.gains.map(clamp_db)),
            level: self.normalize.then_some(self.level),
            crossfade: self.crossfade_secs.min(MAX_CROSSFADE_SECS),
            smart: self.smart,
        }
    }

    /// Guarda as faixas de agora com um nome; o mesmo nome é substituído.
    pub fn save_preset(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let gains = self.gains;
        match self.presets.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
            Some(p) => p.gains = gains,
            None => self.presets.push(Preset { name: name.to_string(), gains }),
        }
        true
    }
}

pub struct Builtin {
    pub pt: &'static str,
    pub en: &'static str,
    pub gains: [f32; BANDS],
}

const fn b(pt: &'static str, en: &'static str, gains: [f32; BANDS]) -> Builtin {
    Builtin { pt, en, gains }
}

pub const BUILTIN: [Builtin; 16] = [
    b("Plano", "Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    b("Acústico", "Acoustic", [4.0, 3.0, 1.0, 1.0, 2.0, 3.0]),
    b("Mais graves", "Bass booster", [6.0, 4.0, 1.0, 0.0, 0.0, 0.0]),
    b("Menos graves", "Bass reducer", [-6.0, -4.0, -1.0, 0.0, 0.0, 0.0]),
    b("Clássica", "Classical", [4.0, 3.0, -1.0, 0.0, 0.0, 3.0]),
    b("Dance", "Dance", [5.0, 6.0, 1.0, 0.0, 2.0, 3.0]),
    b("Eletrônica", "Electronic", [5.0, 3.0, 0.0, -1.0, 2.0, 5.0]),
    b("Hip-hop", "Hip-hop", [6.0, 4.0, 0.0, -1.0, 1.0, 3.0]),
    b("Jazz", "Jazz", [3.0, 2.0, -1.0, -1.0, 1.0, 3.0]),
    b("Pop", "Pop", [-1.0, 1.0, 4.0, 4.0, 1.0, -1.0]),
    b("R&B", "R&B", [4.0, 6.0, 2.0, -1.0, 1.0, 2.0]),
    b("Rock", "Rock", [5.0, 3.0, -1.0, 0.0, 2.0, 4.0]),
    b("Mais agudos", "Treble booster", [0.0, 0.0, 0.0, 1.0, 3.0, 6.0]),
    b("Menos agudos", "Treble reducer", [0.0, 0.0, 0.0, -1.0, -3.0, -6.0]),
    b("Voz em destaque", "Vocal booster", [-2.0, -2.0, 1.0, 4.0, 3.0, 0.0]),
    b("Alto-falante pequeno", "Small speakers", [5.0, 4.0, 2.0, 0.0, -1.0, -2.0]),
];

pub fn clamp_db(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-RANGE_DB, RANGE_DB) } else { 0.0 }
}

pub fn same_gains(a: &[f32; BANDS], b: &[f32; BANDS]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.05)
}

// ---------------------------------------------------------------- processamento

/// Quadros entre um ajuste de coeficientes e outro (~5 ms).
const BLOCK: usize = 256;
/// Quanto cada controle anda por bloco: rápido o bastante para parecer na hora,
/// devagar o bastante para não estalar.
const EQ_STEP_DB: f32 = 0.5;
const GAIN_STEP_DB: f32 = 0.15;
const CEILING: f32 = 0.99;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    const FLAT: Biquad = Biquad { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

    /// Fórmulas do "Audio EQ Cookbook": prateleira nas pontas, sino no meio.
    fn band(index: usize, db: f32, rate: f32) -> Biquad {
        let a = 10f64.powf(db as f64 / 40.0);
        // Nas pontas o canto fica além do rótulo, para 60 Hz e 15 kHz receberem
        // quase todo o ganho.
        let freq = match index {
            0 => 100.0,
            i if i == BANDS - 1 => 10_000.0,
            i => FREQUENCIES[i] as f64,
        };
        let w = std::f64::consts::TAU * freq / rate as f64;
        let (sin, cos) = w.sin_cos();
        let shelf = index == 0 || index == BANDS - 1;
        let (b0, b1, b2, a0, a1, a2) = if shelf {
            // Inverte o sinal dos termos em cosseno para a prateleira de agudos.
            let s = if index == 0 { 1.0 } else { -1.0 };
            let k = 2.0 * a.sqrt() * sin * std::f64::consts::FRAC_1_SQRT_2;
            (
                a * ((a + 1.0) - s * (a - 1.0) * cos + k),
                s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cos),
                a * ((a + 1.0) - s * (a - 1.0) * cos - k),
                (a + 1.0) + s * (a - 1.0) * cos + k,
                s * -2.0 * ((a - 1.0) + s * (a + 1.0) * cos),
                (a + 1.0) + s * (a - 1.0) * cos - k,
            )
        } else {
            let alpha = sin / (2.0 * 0.9);
            (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a)
        };
        Biquad { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0] }
    }

    fn run(&self, x: f64, s: &mut [f64; 2]) -> f64 {
        let y = self.b[0] * x + s[0];
        s[0] = self.b[1] * x - self.a[0] * y + s[1];
        s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Estado de uma música: filtros, ganho atual e limitador.
pub struct Processor {
    rate: f32,
    filters: [Biquad; BANDS],
    memory: [[[f64; 2]; BANDS]; 2],
    bands: [f32; BANDS],
    gain_db: f32,
    limit: f32,
    fresh: bool,
}

impl Processor {
    pub fn new(rate: f32) -> Self {
        Processor {
            rate,
            filters: [Biquad::FLAT; BANDS],
            memory: [[[0.0; 2]; BANDS]; 2],
            bands: [0.0; BANDS],
            gain_db: 0.0,
            limit: 1.0,
            fresh: true,
        }
    }

    /// Começa outra música sem zerar os filtros: o ganho pula direto para o
    /// pedido no próximo bloco.
    pub fn new_track(&mut self) {
        self.fresh = true;
    }

    /// Aplica em `samples` (estéreo intercalado) o equalizador e o ganho pedido.
    /// Sem nada ligado, o áudio passa intocado.
    pub fn process(&mut self, samples: &mut [f32], eq: Option<[f32; BANDS]>, gain_db: f32) {
        let target = eq.unwrap_or_default();
        if self.fresh {
            self.fresh = false;
            self.gain_db = gain_db;
            self.set_bands(target);
        }
        let idle = |v: &[f32; BANDS]| v.iter().all(|g| *g == 0.0);
        if idle(&target) && idle(&self.bands) && gain_db == 0.0 && self.gain_db == 0.0 && self.limit >= 1.0 {
            self.memory = [[[0.0; 2]; BANDS]; 2];
            return;
        }
        let release = 1.0 / (0.15 * self.rate);
        for block in samples.chunks_mut(BLOCK * 2) {
            let mut next = self.bands;
            for (now, want) in next.iter_mut().zip(target) {
                *now += (want - *now).clamp(-EQ_STEP_DB, EQ_STEP_DB);
            }
            if next != self.bands {
                self.set_bands(next);
            }
            self.gain_db += (gain_db - self.gain_db).clamp(-GAIN_STEP_DB, GAIN_STEP_DB);
            let gain = 10f64.powf(self.gain_db as f64 / 20.0);
            for frame in block.chunks_mut(2) {
                let mut peak = 0.0f32;
                for (channel, sample) in frame.iter_mut().enumerate() {
                    let mut v = *sample as f64 * gain;
                    for (filter, state) in self.filters.iter().zip(&mut self.memory[channel]) {
                        v = filter.run(v, state);
                    }
                    *sample = v as f32;
                    peak = peak.max(sample.abs());
                }
                // Reforço não pode estourar: segura na hora e solta devagar.
                self.limit = (self.limit + (1.0 - self.limit) * release).min(1.0);
                if 1.0 - self.limit < 1e-4 {
                    self.limit = 1.0;
                }
                if peak * self.limit > CEILING {
                    self.limit = CEILING / peak;
                }
                for sample in frame {
                    *sample *= self.limit;
                }
            }
        }
    }

    fn set_bands(&mut self, bands: [f32; BANDS]) {
        self.bands = bands;
        for (i, db) in bands.into_iter().enumerate() {
            self.filters[i] = if db == 0.0 { Biquad::FLAT } else { Biquad::band(i, db, self.rate) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Ganho em dB que o processador aplica num tom puro.
    fn response(freq: f32, eq: Option<[f32; BANDS]>, gain_db: f32) -> f32 {
        let amp = 0.02f32;
        let mut buf: Vec<f32> = (0..48_000)
            .flat_map(|i| {
                let v = amp * (std::f32::consts::TAU * freq * i as f32 / RATE).sin();
                [v, v]
            })
            .collect();
        Processor::new(RATE).process(&mut buf, eq, gain_db);
        let tail = &buf[48_000..];
        let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
        20.0 * (rms / (amp / std::f32::consts::SQRT_2)).log10()
    }

    fn only(band: usize, db: f32) -> Option<[f32; BANDS]> {
        let mut g = [0.0; BANDS];
        g[band] = db;
        Some(g)
    }

    #[test]
    fn each_band_boosts_and_cuts_its_own_frequency() {
        for (i, freq) in FREQUENCIES.into_iter().enumerate() {
            let up = response(freq, only(i, 12.0), 0.0);
            let down = response(freq, only(i, -12.0), 0.0);
            assert!(up > 9.0 && up < 13.0, "{freq} Hz: +{up}");
            assert!(down < -9.0 && down > -13.0, "{freq} Hz: {down}");
            // Longe da faixa quase nada muda.
            let far = if i < 3 { 8000.0 } else { 100.0 };
            assert!(response(far, only(i, 12.0), 0.0).abs() < 1.5, "faixa {i} vaza para {far} Hz");
        }
    }

    #[test]
    fn off_or_flat_leaves_the_audio_untouched() {
        let original: Vec<f32> = (0..4096).map(|i| ((i * 37 % 200) as f32 / 100.0) - 1.0).collect();
        for eq in [None, Some([0.0; BANDS])] {
            let mut buf = original.clone();
            Processor::new(RATE).process(&mut buf, eq, 0.0);
            assert_eq!(buf, original);
        }
    }

    #[test]
    fn everything_at_the_top_never_clips() {
        let mut buf: Vec<f32> = (0..96_000).map(|i| (i as f32 * 0.02).sin() * 0.95).collect();
        Processor::new(RATE).process(&mut buf, Some([12.0; BANDS]), 6.0);
        assert!(buf.iter().all(|v| v.abs() <= CEILING + 1e-4));
        assert!(buf.iter().any(|v| v.abs() > 0.9), "o limitador não pode abafar tudo");
    }

    #[test]
    fn a_change_while_playing_arrives_without_a_jump() {
        let mut p = Processor::new(RATE);
        let mut buf = vec![0.1f32; 4096];
        p.process(&mut buf, None, 0.0);
        p.process(&mut buf, None, -12.0);
        assert!(buf[0] > 0.095, "o primeiro quadro muda pouco: {}", buf[0]);
        for _ in 0..40 {
            buf.fill(0.1);
            p.process(&mut buf, None, -12.0);
        }
        assert!((buf[4095] - 0.1 * 0.2512).abs() < 0.001);
    }

    #[test]
    fn normalization_respects_the_peak_except_when_loud() {
        let quiet_song = Loudness { lufs: -24.0, peak_db: -4.0 };
        assert_eq!(Level::Normal.gain_db(quiet_song), 3.0);
        assert_eq!(Level::Loud.gain_db(quiet_song), 13.0);
        let loud_song = Loudness { lufs: -8.0, peak_db: 0.0 };
        assert_eq!(Level::Normal.gain_db(loud_song), -6.0);
        assert_eq!(Level::Quiet.gain_db(loud_song), -11.0);
    }

    #[test]
    fn presets_and_live_settings() {
        let mut s = Settings { gains: [1.0, 2.0, 3.0, 4.0, 5.0, 99.0], ..Default::default() };
        assert_eq!(s.live(), Live::default());
        s.eq_on = true;
        s.normalize = true;
        assert_eq!(s.live().eq.unwrap()[5], RANGE_DB);
        assert_eq!(s.live().level, Some(Level::Normal));
        assert!(!s.save_preset("   "));
        assert!(s.save_preset("Carro"));
        s.gains = [0.0; BANDS];
        assert!(s.save_preset("carro"));
        assert_eq!(s.presets, vec![Preset { name: "Carro".into(), gains: [0.0; BANDS] }]);
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.normalize && !old.eq_on && old.crossfade_secs == 0);
        s.crossfade_secs = 90;
        assert_eq!(s.live().crossfade, MAX_CROSSFADE_SECS);
    }
}
