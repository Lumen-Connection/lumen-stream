//! Mede o volume de cada música (EBU R128, pelo ffmpeg) para a normalização.
//! Medir leva cerca de um segundo, então o resultado fica guardado em
//! `loudness.json` e cada arquivo é medido uma vez só.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    pub lufs: f32,
    pub peak_db: f32,
}

/// A medida de um arquivo. Vazia até chegar; `None` quando não deu para medir.
#[derive(Default)]
pub struct Entry {
    pub value: OnceLock<Option<Loudness>>,
    asked: AtomicBool,
}

pub type Slot = Arc<Entry>;

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    len: u64,
    modified: u64,
    #[serde(flatten)]
    loudness: Loudness,
}

pub struct Store {
    ffmpeg: PathBuf,
    file: PathBuf,
    saved: Mutex<HashMap<String, Saved>>,
    slots: Mutex<HashMap<PathBuf, Slot>>,
}

impl Store {
    pub fn new(ffmpeg: PathBuf, file: PathBuf) -> Arc<Self> {
        let saved = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Arc::new(Store { ffmpeg, file, saved: Mutex::new(saved), slots: Mutex::default() })
    }

    pub fn slot(&self, path: &Path) -> Slot {
        self.slots.lock().unwrap().entry(path.to_path_buf()).or_default().clone()
    }

    /// Começa a medir, se ainda não houver medida nem alguém medindo.
    pub fn measure(self: &Arc<Self>, path: &Path) {
        let slot = self.slot(path);
        if slot.value.get().is_some() || slot.asked.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some(stamp) = stamp(path) else {
            let _ = slot.value.set(None);
            return;
        };
        let key = path.to_string_lossy().into_owned();
        if let Some(s) = self.saved.lock().unwrap().get(&key) {
            if (s.len, s.modified) == stamp {
                let _ = slot.value.set(Some(s.loudness));
                return;
            }
        }
        let (store, path, waiting) = (self.clone(), path.to_path_buf(), slot.clone());
        let spawned = std::thread::Builder::new().name("lumen-loudness".into()).spawn(move || {
            let found = analyze(&store.ffmpeg, &path);
            let _ = waiting.value.set(found);
            if let Some(loudness) = found {
                store.keep(key, Saved { len: stamp.0, modified: stamp.1, loudness });
            }
        });
        if spawned.is_err() {
            let _ = slot.value.set(None);
        }
    }

    fn keep(&self, key: String, value: Saved) {
        // O cadeado vale também para a escrita: duas medidas não gravam juntas.
        let mut saved = self.saved.lock().unwrap();
        saved.insert(key, value);
        if let Ok(json) = serde_json::to_vec(&*saved) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, &self.file).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((meta.len(), modified))
}

fn analyze(ffmpeg: &Path, path: &Path) -> Option<Loudness> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-nostats", "-i"]).arg(path);
    cmd.args(["-map", "0:a:0", "-af", "ebur128=peak=sample:framelog=verbose", "-f", "null", "-"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse(&String::from_utf8_lossy(&out.stderr))
}

/// Lê o resumo do filtro `ebur128`. Silêncio não tem volume a corrigir.
fn parse(log: &str) -> Option<Loudness> {
    let summary = &log[log.rfind("Summary:")?..];
    let number = |key: &str| {
        summary
            .lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
    };
    let lufs = number("I:")?;
    (lufs > -69.0).then(|| Loudness { lufs, peak_db: number("Peak:").unwrap_or(0.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_summary_of_ebur128() {
        let log = "[x] t: 1 I: -40.0 LUFS\n[x] Summary:\n\n  Integrated loudness:\n    I:         -29.2 LUFS\n    Threshold: -39.5 LUFS\n\n  Sample peak:\n    Peak:      -16.0 dBFS\n";
        assert_eq!(parse(log), Some(Loudness { lufs: -29.2, peak_db: -16.0 }));
        assert_eq!(parse("Summary:\n  I: -70.0 LUFS\n  Peak: -inf dBFS\n"), None);
        assert_eq!(parse("sem resumo"), None);
    }

    /// Precisa do ffmpeg no PATH: `cargo test -- --ignored measures`.
    #[test]
    #[ignore]
    fn measures_a_file_once_and_remembers_it() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tom é.wav");
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=3"])
            .arg(&wav)
            .status()
            .unwrap();
        assert!(ok.success());
        let cache = dir.path().join("loudness.json");
        let store = Store::new("ffmpeg".into(), cache.clone());
        store.measure(&wav);
        let found = store.slot(&wav).value.wait().expect("mediu");
        // O `sine` do ffmpeg sai a -18 dBFS de pico, ~ -21 LUFS.
        assert!(found.lufs < -18.0 && found.lufs > -25.0, "{found:?}");
        assert!((found.peak_db + 18.0).abs() < 1.0, "{found:?}");
        for _ in 0..100 {
            if cache.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Com um ffmpeg que não existe, a medida só pode vir do arquivo.
        let again = Store::new("nao-existe".into(), cache);
        again.measure(&wav);
        assert_eq!(*again.slot(&wav).value.wait(), Some(found));
    }
}
