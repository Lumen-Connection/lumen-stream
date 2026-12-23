//! Arquivos → biblioteca: varredura de pastas e leitura de tags.

use std::path::{Path, PathBuf};

use lofty::file::AudioFile;
use lofty::prelude::{Accessor, ItemKey, TaggedFileExt};

use super::library::{Extra, Library, NewTrack};

const EXTENSIONS: [&str; 14] = [
    "mp3", "m4a", "aac", "flac", "ogg", "oga", "opus", "wav", "wma", "aiff", "aif", "ape", "wv",
    "mka",
];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Todos os áudios sob `root`, sem seguir links simbólicos (que podem dar volta).
pub fn find_audio(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            if kind.is_dir() && !hidden {
                pending.push(e.path());
            } else if kind.is_file() && is_audio(&e.path()) {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

/// Título, artista, álbum e duração. Sem tag, vale o nome do arquivo
/// (`Artista - Título`, o formato que os downloads usam).
pub fn read(path: &Path) -> NewTrack {
    let mut t = NewTrack { path: path.to_string_lossy().into_owned(), ..Default::default() };
    if let Ok(file) = lofty::read_from_path(path) {
        t.duration_ms = file.properties().duration().as_millis() as i64;
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            let clean = |s: Option<std::borrow::Cow<str>>| s.unwrap_or_default().trim().to_string();
            t.title = clean(tag.title());
            t.artist = clean(tag.artist());
            t.album = clean(tag.album());
            let text = |k| tag.get_string(k).unwrap_or_default().trim().to_string();
            let number = |k| leading_number(&text(k));
            t.extra = Extra {
                genre: clean(tag.genre()),
                year: match number(ItemKey::Year) {
                    0 => number(ItemKey::RecordingDate),
                    y => y,
                },
                track_no: tag.track().unwrap_or(0) as i64,
                disc_no: tag.disk().unwrap_or(0) as i64,
                bpm: match number(ItemKey::IntegerBpm) {
                    0 => number(ItemKey::Bpm),
                    n => n,
                },
                album_artist: text(ItemKey::AlbumArtist),
                read: true,
            };
        }
    }
    if t.title.is_empty() {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (artist, title) = split_name(&stem);
        t.title = title;
        if t.artist.is_empty() {
            t.artist = artist;
        }
    }
    t
}

/// O que a biblioteca guarda das etiquetas editadas na tela.
pub fn extra_of(t: &crate::download::engine::AudioTags) -> super::library::Extra {
    super::library::Extra {
        genre: t.genre.trim().to_string(),
        year: leading_number(&t.year),
        track_no: leading_number(&t.track),
        bpm: leading_number(&t.bpm),
        album_artist: t.album_artist.trim().to_string(),
        read: true,
        ..Default::default()
    }
}

/// "1997-08-12" → 1997, "128.02" → 128. Sem número no começo, 0.
pub fn leading_number(s: &str) -> i64 {
    let digits: String = s.trim().chars().take_while(char::is_ascii_digit).take(6).collect();
    digits.parse().unwrap_or(0)
}

/// Lê os arquivos que ainda não foram: os que vieram de um banco antigo não têm
/// gênero nem ano, e às vezes nem duração. `ffmpeg` mede o que a leitura não souber.
/// Devolve quantas durações foram acertadas.
pub fn read_pending(lib: &Library, ffmpeg: Option<&Path>) -> usize {
    let mut fixed = 0;
    for (n, (id, path)) in lib.unread_tracks().into_iter().enumerate() {
        let file = Path::new(&path);
        if !file.is_file() {
            continue;
        }
        let mut t = read(file);
        if t.duration_ms == 0 {
            t.duration_ms = ffmpeg.and_then(|f| measure(f, file)).unwrap_or(0);
        }
        fixed += usize::from(t.duration_ms > 0);
        lib.set_extra(id, &t.extra, t.duration_ms);
        // A tela acompanha sem reler a biblioteca a cada arquivo.
        if n % 50 == 49 {
            super::library::bump();
        }
    }
    super::library::bump();
    fixed
}

fn measure(ffmpeg: &Path, file: &Path) -> Option<i64> {
    let mut c = std::process::Command::new(ffmpeg);
    c.args(["-hide_banner", "-i"]).arg(file).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sem janela de console
    }
    // Sem saída o ffmpeg termina com erro, mas antes conta o que leu.
    let out = c.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let clock = text.split("Duration:").nth(1)?.split(',').next()?.trim();
    let mut parts = clock.split(':');
    let (h, m, s): (f64, f64, f64) =
        (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(((h * 3600.0 + m * 60.0 + s) * 1000.0) as i64)
}

/// `Artista - Título` → as duas partes; sem separador, tudo é título.
pub fn split_name(stem: &str) -> (String, String) {
    match stem.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => {
            (a.trim().to_string(), t.trim().to_string())
        }
        _ => (String::new(), stem.trim().to_string()),
    }
}

/// Letra num `.lrc` ao lado do arquivo, gravada nele ou, por último, num `.txt` de
/// mesmo nome (é o que a transcrição salva).
pub fn read_lyrics(path: &Path) -> Option<String> {
    let sidecar = std::fs::read_to_string(path.with_extension("lrc")).ok();
    sidecar
        .or_else(|| {
            let file = lofty::read_from_path(path).ok()?;
            let tags = file.tags().iter();
            tags.filter_map(|t| t.get_string(ItemKey::Lyrics).or(t.get_string(ItemKey::UnsyncLyrics)))
                .map(str::to_string)
                .next()
        })
        .or_else(|| std::fs::read_to_string(path.with_extension("txt")).ok())
        .filter(|s| !s.trim().is_empty())
}

/// Uma linha de letra; `at_ms` existe nas letras sincronizadas (LRC).
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub at_ms: Option<i64>,
    pub text: String,
}

/// Lê LRC (`[01:23.45]texto`, com vários tempos por linha) ou texto puro.
pub fn parse_lyrics(raw: &str) -> Vec<LyricLine> {
    let mut timed = Vec::new();
    let mut plain = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        let mut meta = false;
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match parse_stamp(tag) {
                Some(ms) => times.push(ms),
                None if times.is_empty() && is_meta(tag) => meta = true,
                None => break,
            }
            rest = after.trim_start();
        }
        let text = rest.trim().to_string();
        for ms in &times {
            timed.push(LyricLine { at_ms: Some(*ms), text: text.clone() });
        }
        if times.is_empty() && !meta {
            plain.push(LyricLine { at_ms: None, text });
        }
    }
    if timed.is_empty() {
        return plain;
    }
    timed.sort_by_key(|l| l.at_ms);
    timed
}

fn parse_stamp(tag: &str) -> Option<i64> {
    let (min, sec) = tag.split_once(':')?;
    let min: i64 = min.trim().parse().ok()?;
    let sec: f64 = sec.trim().replace(':', ".").parse().ok()?;
    Some(min * 60_000 + (sec * 1000.0).round() as i64)
}

/// Cabeçalho de LRC, como `[ar:Artista]`.
fn is_meta(tag: &str) -> bool {
    ["ar", "ti", "al", "by", "offset", "length", "re", "ve", "au", "la"]
        .contains(&tag.split(':').next().unwrap_or("").trim().to_ascii_lowercase().as_str())
        && tag.contains(':')
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScanResult {
    pub found: usize,
    pub added: usize,
}

/// Varre as pastas e inclui o que for novo. Arquivos já conhecidos nem são
/// abertos, então repetir a varredura é rápido. `progress(feitos, total)`.
pub fn scan(lib: &Library, roots: &[PathBuf], progress: impl Fn(usize, usize)) -> ScanResult {
    let files: Vec<PathBuf> = roots.iter().flat_map(|r| find_audio(r)).collect();
    let known: std::collections::HashSet<String> =
        lib.tracks().into_iter().filter(|t| !t.missing).map(|t| t.path).collect();
    let mut out = ScanResult { found: files.len(), added: 0 };
    for (i, file) in files.iter().enumerate() {
        progress(i, files.len());
        if known.contains(file.to_string_lossy().as_ref()) {
            continue;
        }
        if let Ok((_, true)) = lib.add_track(&read(file)) {
            out.added += 1;
        }
    }
    refresh_missing(lib);
    out
}

/// Marca (ou desmarca) faixas cujo arquivo sumiu. Não apaga: o disco externo pode
/// só estar desconectado.
pub fn refresh_missing(lib: &Library) {
    for t in lib.tracks() {
        let missing = !Path::new(&t.path).exists();
        if missing != t.missing {
            lib.set_missing(t.id, missing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_audio_recursively_and_ignores_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("Banda/Disco");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(dir.path().join(".cache")).unwrap();
        for f in ["Banda/Disco/a.MP3", "b.opus", "capa.jpg", ".cache/c.mp3"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        let names: Vec<String> = find_audio(dir.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.MP3", "b.opus"]);
    }

    #[test]
    fn rescanning_adds_nothing_and_marks_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("Banda - Música.mp3");
        std::fs::write(&f, "x").unwrap();
        let lib = Library::in_memory();
        let roots = [dir.path().to_path_buf()];
        assert_eq!(scan(&lib, &roots, |_, _| {}), ScanResult { found: 1, added: 1 });
        assert_eq!(scan(&lib, &roots, |_, _| {}).added, 0);
        let t = &lib.tracks()[0];
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("Banda", "Música"));

        let away = dir.path().join("fora");
        std::fs::rename(&f, &away).unwrap();
        scan(&lib, &roots, |_, _| {});
        assert!(lib.tracks()[0].missing, "sumiu, mas continua na biblioteca");
        std::fs::rename(&away, &f).unwrap();
        scan(&lib, &roots, |_, _| {});
        assert!(!lib.tracks()[0].missing);
    }

    #[test]
    fn file_name_splits_into_artist_and_title() {
        let s = |x: &str| split_name(x);
        assert_eq!(s("A - B - C"), ("A".into(), "B - C".into()));
        assert_eq!(s("Só título"), (String::new(), "Só título".into()));
        assert_eq!(s("hífen-colado"), (String::new(), "hífen-colado".into()));
    }

    #[test]
    fn the_timed_file_wins_over_the_plain_text_next_to_the_song() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("a.webm");
        assert_eq!(read_lyrics(&song), None);
        std::fs::write(dir.path().join("a.txt"), "texto solto").unwrap();
        assert_eq!(read_lyrics(&song).as_deref(), Some("texto solto"));
        std::fs::write(dir.path().join("a.lrc"), "[00:01.00]com tempo").unwrap();
        assert_eq!(parse_lyrics(&read_lyrics(&song).unwrap())[0].at_ms, Some(1000));
    }

    #[test]
    fn lrc_is_sorted_and_plain_text_passes_through() {
        let lrc = "[ar:Banda]\n[00:10.50][00:30.00]refrão\n[00:05]começo\n";
        let got: Vec<_> = parse_lyrics(lrc).into_iter().map(|l| (l.at_ms.unwrap(), l.text)).collect();
        let want = [(5000, "começo"), (10_500, "refrão"), (30_000, "refrão")];
        assert_eq!(got, want.map(|(ms, t)| (ms, t.to_string())));
        let plain = parse_lyrics("[Verso 1]\numa linha\n");
        assert_eq!(plain[0].text, "[Verso 1]");
        assert!(plain.iter().all(|l| l.at_ms.is_none()));
    }
}
