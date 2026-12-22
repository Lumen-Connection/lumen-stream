//! Procura do clipe de uma música no YouTube.
//!
//! Nada daqui roda sozinho: ouvir uma música da biblioteca não pode avisar a
//! ninguém o que se está ouvindo. Só a janela do clipe chama, num clique.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::import::{self, Candidate, fold};
use crate::download::engine::{DownloadEngine, friendly_error};

const SHOWN: usize = 6;
/// Acima disto é show inteiro, coletânea ou "1 hour version".
const LONGEST_MS: i64 = 20 * 60_000;
const TIMEOUT: Duration = Duration::from_secs(60);

/// O que o título e o canal dizem sobre a imagem do vídeo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Clip,
    Unknown,
    Live,
    Lyrics,
    /// Só a capa parada: canal automático ou "áudio oficial".
    Still,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration_ms: i64,
    pub kind: Kind,
}

impl Found {
    pub fn url(&self) -> String {
        format!("{WATCH}{}", self.id)
    }
}

const WATCH: &str = "https://www.youtube.com/watch?v=";

/// O texto da busca, inteiro. A janela mostra este mesmo antes de enviar.
pub fn query(artist: &str, title: &str) -> String {
    format!("{} official video", name(artist, title))
}

pub fn name(artist: &str, title: &str) -> String {
    let artist = artist.trim();
    if artist.is_empty() { title.trim().to_string() } else { format!("{artist} - {}", title.trim()) }
}

pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("clips")
}

/// Se o arquivo foi baixado por aqui. Vídeo escolhido no computador é da pessoa:
/// o app desfaz a ligação, mas nunca apaga o arquivo.
pub fn is_ours(path: &Path) -> bool {
    path.starts_with(dir())
}

/// Quantos clipes baixados e quantos bytes.
pub fn usage() -> (usize, u64) {
    files().iter().filter_map(|f| f.metadata().ok()).fold((0, 0), |(n, b), m| (n + 1, b + m.len()))
}

pub fn files() -> Vec<PathBuf> {
    let Ok(all) = std::fs::read_dir(dir()) else { return Vec::new() };
    all.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()
}

/// Um clipe baixado, para decidir o que sai quando falta espaço.
pub struct Stored {
    pub path: PathBuf,
    pub bytes: u64,
    /// Zero: nenhuma música o usa mais.
    pub seen_at: i64,
    pub keep: bool,
}

/// O que tirar para caber em `limit`: primeiro o visto há mais tempo.
pub fn excess(mut all: Vec<Stored>, limit: u64) -> Vec<PathBuf> {
    let mut total: u64 = all.iter().map(|s| s.bytes).sum();
    all.sort_by_key(|s| s.seen_at);
    let mut out = Vec::new();
    for s in all {
        if total <= limit {
            break;
        }
        if !s.keep {
            total -= s.bytes;
            out.push(s.path);
        }
    }
    out
}

/// Manda para a Lixeira. Em segundo plano e com insistência: o ffmpeg que mostrava
/// o clipe pode levar um instante para soltar o arquivo.
pub fn trash(paths: Vec<PathBuf>) {
    let paths: Vec<PathBuf> = paths.into_iter().filter(|p| is_ours(p)).collect();
    std::thread::spawn(move || {
        for p in paths {
            for attempt in 0..10 {
                match trash::delete(&p) {
                    Ok(()) => break,
                    Err(_) if !p.exists() => break,
                    Err(e) if attempt == 9 => crate::applog::error(&format!("clipe para a lixeira: {e}")),
                    Err(_) => std::thread::sleep(Duration::from_millis(300)),
                }
            }
        }
    });
}

pub async fn search(
    engine: &DownloadEngine,
    artist: &str,
    title: &str,
    duration_ms: i64,
) -> Result<Vec<Found>, String> {
    let target = format!("ytsearch15:{}", query(artist, title));
    let json = tokio::time::timeout(TIMEOUT, import::ytdlp_json(engine, &target))
        .await
        .map_err(|_| "A busca demorou demais. Tente de novo.".to_string())?
        .map_err(|e| friendly_error(&e))?;
    let want = import::Item {
        title: title.into(),
        artist: artist.into(),
        duration_ms,
        ..Default::default()
    };
    Ok(rank(&want, import::entries(&json)))
}

fn rank(want: &import::Item, all: impl Iterator<Item = Candidate>) -> Vec<Found> {
    // Sem a duração sobram os nomes: 3 ou 1 pelo título, mais 2 pelo artista.
    let names = import::Item { duration_ms: 0, ..want.clone() };
    let mut scored: Vec<(i32, Found)> = all
        // Sem duração é transmissão ao vivo em andamento.
        .filter(|c| c.duration_ms > 0 && c.duration_ms <= LONGEST_MS)
        .filter_map(|c| {
            let (base, _) = import::score(want, &c);
            let (kind, points) = judge(&want.title, &c);
            let id = c.url.strip_prefix(WATCH)?.to_string();
            // Só o artista, ou nem isso: é outra música, mesmo com a duração igual.
            let other = matches!(import::score(&names, &c).0, 0 | 2);
            let f = Found { id, title: c.title, channel: c.channel, duration_ms: c.duration_ms, kind };
            (!other).then_some((base + points, f))
        })
        .collect();
    // Ordenação estável: empate fica na ordem de relevância do YouTube.
    scored.sort_by_key(|(n, _)| -n);
    scored.into_iter().map(|(_, f)| f).take(SHOWN).collect()
}

fn judge(wanted: &str, c: &Candidate) -> (Kind, i32) {
    // Espaços nas pontas para comparar palavras inteiras: "live" não está em "alive".
    let title = format!(" {} ", fold(&c.title));
    let wanted = format!(" {} ", fold(wanted));
    // Se a própria música se chama "Live Forever", a palavra não diz nada.
    let says = |words: &[&str]| {
        words.iter().any(|w| {
            let w = format!(" {w} ");
            title.contains(&w) && !wanted.contains(&w)
        })
    };
    let mut n = 0;
    if says(&["cover", "karaoke", "instrumental", "reaction", "react", "nightcore", "slowed", "sped up", "8d", "remix", "tutorial"]) {
        n -= 5;
    }
    if c.channel.ends_with(" - Topic") || says(&["audio", "audio oficial", "official audio", "visualizer", "full album"]) {
        return (Kind::Still, n - 6);
    }
    if says(&["lyric", "lyrics", "letra", "legendado", "traducao"]) {
        return (Kind::Lyrics, n - 4);
    }
    if says(&["live", "ao vivo", "en vivo", "acustico", "acoustic", "live session"]) {
        return (Kind::Live, n - 3);
    }
    if says(&["official video", "official music video", "official hd video", "official 4k video", "music video", "video oficial", "clipe oficial", "videoclipe", "videoclip", "clipe", "clip officiel", "mv", "m v"]) {
        return (Kind::Clip, n + 4);
    }
    (Kind::Unknown, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, title: &str, channel: &str, secs: i64) -> Candidate {
        Candidate {
            url: format!("{WATCH}{id}"),
            title: title.into(),
            channel: channel.into(),
            duration_ms: secs * 1000,
        }
    }

    fn song(artist: &str, title: &str, secs: i64) -> import::Item {
        import::Item { title: title.into(), artist: artist.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn the_official_clip_comes_first_and_the_still_cover_last() {
        let want = song("Oasis", "Live Forever", 276);
        let got = rank(
            &want,
            [
                c("topic", "Live Forever", "Oasis - Topic", 276),
                c("cover", "Oasis - Live Forever (cover)", "Fulano", 276),
                c("letra", "Oasis - Live Forever (Lyrics)", "Letras", 276),
                c("clipe", "Oasis - Live Forever (Official Video)", "Oasis", 290),
                c("outro", "Receita de bolo", "Cozinha", 276),
                c("show", "Oasis live forever full concert", "Oasis", 7200),
                c("aovivo", "Oasis - Live Forever (Live at Knebworth)", "Oasis", 300),
            ]
            .into_iter(),
        );
        let ids: Vec<&str> = got.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids[0], "clipe");
        assert_eq!(got[0].kind, Kind::Clip, "“live” é do nome da música");
        assert!(!ids.contains(&"outro") && !ids.contains(&"show"), "{ids:?}");
        assert_eq!(got.iter().find(|f| f.id == "topic").unwrap().kind, Kind::Still);
        assert_eq!(got.iter().find(|f| f.id == "letra").unwrap().kind, Kind::Lyrics);
    }

    #[test]
    fn portuguese_titles_and_missing_artist() {
        let want = song("", "Construção", 384);
        let got = rank(&want, [c("a", "Construção (Clipe Oficial)", "Canal", 390)].into_iter());
        assert_eq!(got[0].kind, Kind::Clip);
        assert_eq!(name("", " Construção "), "Construção");
        assert_eq!(query("Chico Buarque", "Construção"), "Chico Buarque - Construção official video");
    }

    #[test]
    fn only_downloaded_files_are_ours_to_delete() {
        assert!(is_ours(&dir().join("abc.mp4")));
        assert!(!is_ours(Path::new("/filmes/clips/abc.mp4")));
    }

    #[test]
    fn the_least_recently_watched_leaves_first_and_kept_ones_stay() {
        let s = |name: &str, bytes, seen_at, keep| Stored { path: name.into(), bytes, seen_at, keep };
        let all = || vec![s("novo", 40, 300, false), s("mantido", 40, 1, true), s("velho", 40, 100, false), s("solto", 10, 0, false)];
        let names = |limit| excess(all(), limit).iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(names(130).is_empty(), "cabe exatamente");
        assert_eq!(names(125), ["solto"]);
        assert_eq!(names(90), ["solto", "velho"]);
        assert_eq!(names(0), ["solto", "velho", "novo"], "o mantido não sai nem sem espaço");
    }

    /// Rede de verdade: `cargo test -- --ignored finds_and_downloads`.
    #[tokio::test]
    #[ignore]
    async fn finds_and_downloads_a_real_clip() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = DownloadEngine::new(tmp.path().join("saida")).await.unwrap();
        let found = search(&engine, "Rick Astley", "Never Gonna Give You Up", 213_000).await.unwrap();
        println!("{found:#?}");
        assert_eq!(found[0].kind, Kind::Clip);

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = std::sync::Mutex::new(Vec::new());
        let dest = tmp.path().join("clips");
        let file = engine.fetch_clip(&found[0].id, &dest, stop, |f| seen.lock().unwrap().push(f)).await.unwrap();
        let clip = super::super::clip::probe(engine.ffmpeg_path(), &file).unwrap();
        println!("{clip:?} {} bytes", file.metadata().unwrap().len());
        assert!(clip.duration_ms.abs_diff(found[0].duration_ms as u64) < 3000);
        let seen = seen.into_inner().unwrap();
        assert!(seen.len() > 3 && seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        let left: Vec<_> = std::fs::read_dir(&dest).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "sobrou arquivo parcial: {left:?}");

        // Cancelar no meio não deixa nada para trás.
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let other = tmp.path().join("cancelado");
        let r = engine
            .fetch_clip(&found[0].id, &other, stop, move |_| flag.store(true, std::sync::atomic::Ordering::Relaxed))
            .await;
        assert!(r.is_err());
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
    }
}
