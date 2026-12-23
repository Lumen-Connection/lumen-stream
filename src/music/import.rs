//! Importar playlist do Spotify ou do YouTube para a biblioteca.
//!
//! O Spotify só fornece a lista (pela página pública de incorporação, sem conta):
//! cada faixa é procurada no YouTube e recebe uma nota de semelhança. O que não
//! convence fica desmarcado para o usuário decidir, em vez de baixar a música
//! errada em silêncio.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::download::engine::{DownloadEngine, friendly_error};

/// Buscas simultâneas: mais que isso e o YouTube começa a recusar.
const PARALLEL: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: String,
    pub artist: String,
    pub duration_ms: i64,
    /// Vídeo escolhido. Vazio enquanto procura, ou quando nada serviu.
    pub url: String,
    pub found_title: String,
    pub confident: bool,
    pub checked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Reading,
    /// Procurando cada faixa no YouTube. A seleção fica travada até acabar: antes,
    /// marcar durante a busca era desfeito quando o resultado chegava.
    Matching { done: usize, total: usize },
    Ready,
    Failed,
    /// Atualizando uma playlist que já tem tudo.
    UpToDate,
}

#[derive(Default)]
pub struct ImportState {
    pub phase: Phase,
    pub name: String,
    pub items: Vec<Item>,
    pub error: String,
    /// O link lido, para a playlist lembrar de onde veio.
    pub source: String,
    /// Tudo o que estava na lista, inclusive o que não foi mostrado.
    pub seen: Vec<String>,
    /// Playlist que recebe as novas, em vez de criar outra.
    pub target: Option<i64>,
    /// Muda a cada importação; uma busca antiga que termine depois é ignorada.
    generation: u64,
}

impl ImportState {
    pub fn editable(&self) -> bool {
        self.phase == Phase::Ready
    }

    /// O que passa a ser conhecido da lista. Quem não foi achado fica de fora, para
    /// aparecer de novo na próxima busca.
    pub fn known(&self) -> Vec<String> {
        let lost: HashSet<String> =
            self.items.iter().filter(|i| i.url.is_empty()).map(|i| song_key(&i.title, &i.artist)).collect();
        self.seen.iter().filter(|k| !lost.contains(*k)).cloned().collect()
    }

    pub fn selected(&self) -> Vec<Item> {
        self.items.iter().filter(|i| i.checked && !i.url.is_empty()).cloned().collect()
    }
}

/// Buscar só o que falta numa playlist que já existe.
pub struct Update {
    pub playlist: i64,
    /// O que já foi mostrado deste link.
    pub known: HashSet<String>,
    /// As músicas que ela tem (`song_key`): valem mesmo sem o link guardado.
    pub have: HashSet<String>,
}

impl Update {
    fn knows(&self, i: &Item) -> bool {
        self.known.contains(&i.key()) || self.have.contains(&song_key(&i.title, &i.artist))
    }
}

/// Mesma música, ainda que um título venha com "(Official Video)".
pub fn song_key(title: &str, artist: &str) -> String {
    let (title, artist) = super::titles::clean(title, artist);
    let first = super::artists::split(&artist, &Default::default(), &Default::default());
    let who = first.first().map(|a| super::artists::key(a)).unwrap_or_default();
    format!("{}|{who}", super::artists::key(&title))
}

impl Item {
    /// Identifica o item na lista de origem.
    fn key(&self) -> String {
        // Do Spotify o vídeo só vem depois da busca: vale o nome.
        if self.url.is_empty() { song_key(&self.title, &self.artist) } else { self.url.clone() }
    }
}

pub type Shared = Arc<Mutex<ImportState>>;

#[derive(Debug, PartialEq)]
pub enum Source {
    Spotify { kind: &'static str, id: String },
    YouTube(String),
}

pub fn parse_source(url: &str) -> Option<Source> {
    if let Some(id) = crate::queue::playlist_id_from_url(url) {
        return Some(Source::YouTube(id));
    }
    let id = crate::queue::spotify_playlist_id(url)?;
    Some(match id.strip_prefix("album:") {
        Some(album) => Source::Spotify { kind: "album", id: album.to_string() },
        None => Source::Spotify { kind: "playlist", id },
    })
}

pub fn cancel(state: &Shared) {
    let mut s = state.lock().unwrap();
    let generation = s.generation + 1;
    *s = ImportState { generation, ..Default::default() };
}

/// `link` já foi reconhecido por `parse_source`, que deu `source`.
pub fn start(
    state: &Shared,
    engine: Arc<DownloadEngine>,
    source: Source,
    link: &str,
    only_new: Option<Update>,
    ctx: egui::Context,
) {
    cancel(state);
    let generation = {
        let mut s = state.lock().unwrap();
        s.phase = Phase::Reading;
        s.source = link.trim().to_string();
        s.target = only_new.as_ref().map(|u| u.playlist);
        s.generation
    };
    let state = state.clone();
    tokio::spawn(async move {
        // Só mexe no estado se esta ainda for a importação na tela.
        let update = {
            let state = state.clone();
            let ctx = ctx.clone();
            Arc::new(move |f: &mut dyn FnMut(&mut ImportState)| {
                let mut s = state.lock().unwrap();
                let alive = s.generation == generation;
                if alive {
                    f(&mut s);
                }
                ctx.request_repaint();
                alive
            })
        };
        let spotify = matches!(source, Source::Spotify { .. });
        let listing = match &source {
            Source::YouTube(id) => read_youtube(&engine, id).await,
            Source::Spotify { kind, id } => read_spotify(kind, id).await,
        };
        let (name, mut items) = match listing {
            Ok((_, items)) if items.is_empty() => {
                update(&mut |s| s.phase = Phase::Failed);
                return;
            }
            Ok(x) => x,
            Err(e) => {
                let msg = friendly_error(&e);
                update(&mut |s| {
                    s.phase = Phase::Failed;
                    s.error = msg.clone();
                });
                return;
            }
        };
        let seen: Vec<String> = items.iter().map(Item::key).collect();
        if let Some(u) = &only_new {
            items.retain(|i| !u.knows(i));
        }
        if items.is_empty() {
            update(&mut |s| {
                s.seen = seen.clone();
                s.phase = Phase::UpToDate;
            });
            return;
        }
        let total = items.len();
        let alive = update(&mut |s| {
            s.name = name.clone();
            s.seen = seen.clone();
            s.items = items.clone();
            s.phase = if spotify { Phase::Matching { done: 0, total } } else { Phase::Ready };
        });
        if !spotify || !alive {
            return;
        }

        let gate = Arc::new(tokio::sync::Semaphore::new(PARALLEL));
        let mut running = tokio::task::JoinSet::new();
        for (i, item) in items.into_iter().enumerate() {
            let (engine, gate, update) = (engine.clone(), gate.clone(), update.clone());
            running.spawn(async move {
                let Ok(_permit) = gate.acquire().await else { return };
                if !update(&mut |_| {}) {
                    return; // cancelada: não gasta mais buscas
                }
                let found = search(&engine, &item).await;
                update(&mut |s| {
                    if let (Some(slot), Some(m)) = (s.items.get_mut(i), &found) {
                        slot.url = m.url.clone();
                        slot.found_title = m.title.clone();
                        slot.confident = m.confident;
                        slot.checked = m.confident;
                    }
                    if let Phase::Matching { done, .. } = &mut s.phase {
                        *done += 1;
                    }
                });
            });
        }
        while running.join_next().await.is_some() {}
        update(&mut |s| s.phase = Phase::Ready);
    });
}

async fn read_spotify(kind: &str, id: &str) -> Result<(String, Vec<Item>), String> {
    let html = reqwest::Client::new()
        .get(format!("https://open.spotify.com/embed/{kind}/{id}"))
        // Sem cara de navegador a página às vezes vem sem a lista.
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_spotify(&html))
}

async fn read_youtube(engine: &DownloadEngine, id: &str) -> Result<(String, Vec<Item>), String> {
    let url = format!("https://www.youtube.com/playlist?list={id}");
    let json = ytdlp_json(engine, &url).await?;
    let name = json["title"].as_str().unwrap_or_default().to_string();
    let items = entries(&json)
        .map(|c| Item {
            found_title: c.title.clone(),
            // Canais automáticos se chamam "Artista - Topic".
            artist: c.channel.trim_end_matches(" - Topic").to_string(),
            title: c.title,
            duration_ms: c.duration_ms,
            url: c.url,
            confident: true,
            checked: true,
        })
        .collect();
    Ok((name, items))
}

pub(super) async fn ytdlp_json(engine: &DownloadEngine, target: &str) -> Result<Value, String> {
    let mut cmd = engine.ytdlp_command();
    cmd.args(["--no-warnings", "--flat-playlist", "-J", "--"]).arg(target);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let out = cmd.output().await.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

pub(super) struct Candidate {
    pub url: String,
    pub title: String,
    pub channel: String,
    pub duration_ms: i64,
}

pub(super) fn entries(json: &Value) -> impl Iterator<Item = Candidate> + '_ {
    json["entries"].as_array().into_iter().flatten().filter_map(|e| {
        let title = e["title"].as_str()?.to_string();
        // Itens apagados ou privados vêm na lista sem duração e sem canal.
        if title.starts_with("[Deleted") || title.starts_with("[Private") {
            return None;
        }
        Some(Candidate {
            url: format!("https://www.youtube.com/watch?v={}", e["id"].as_str()?),
            title,
            channel: e["channel"].as_str().or(e["uploader"].as_str()).unwrap_or_default().to_string(),
            duration_ms: (e["duration"].as_f64().unwrap_or(0.0) * 1000.0) as i64,
        })
    })
}

struct Match {
    url: String,
    title: String,
    confident: bool,
}

async fn search(engine: &DownloadEngine, want: &Item) -> Option<Match> {
    let query = format!("ytsearch5:{} - {}", want.artist, want.title);
    let json = ytdlp_json(engine, &query).await.ok()?;
    entries(&json)
        .map(|c| (score(want, &c), c))
        // Empate fica com o primeiro: é a ordem de relevância do YouTube.
        .reduce(|best, x| if x.0.0 > best.0.0 { x } else { best })
        .map(|((_, confident), c)| Match { url: c.url, title: c.title, confident })
}

/// Nota de semelhança e se dá para confiar nela sem perguntar.
pub(super) fn score(want: &Item, got: &Candidate) -> (i32, bool) {
    let title = fold(&got.title);
    let wanted = fold(&want.title);
    let mut n = 0;
    let exact = !wanted.is_empty() && title.contains(&wanted);
    if exact {
        n += 3;
    } else {
        let words: Vec<&str> = wanted.split(' ').filter(|w| w.len() > 2).collect();
        let hits = words.iter().filter(|w| title.contains(**w)).count();
        if !words.is_empty() && hits * 2 >= words.len() {
            n += 1;
        }
    }
    let first_artist = fold(want.artist.split(',').next().unwrap_or_default());
    let artist = !first_artist.is_empty()
        && (title.contains(&first_artist) || fold(&got.channel).contains(&first_artist));
    if artist {
        n += 2;
    }
    let mut timing = false;
    if want.duration_ms > 0 && got.duration_ms > 0 {
        let diff = (want.duration_ms - got.duration_ms).abs() / 1000;
        timing = diff <= 25;
        n += match diff {
            0..=10 => 3,
            11..=25 => 1,
            91.. => -3,
            _ => 0,
        };
    }
    (n, (exact && (artist || timing)) || n >= 5)
}

/// Minúsculas, sem acento nem pontuação: para comparar e para buscar.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'è'..='ë' | 'ē' | 'ę' | 'ě' => out.push('e'),
            'ì'..='ï' | 'ī' | 'ı' => out.push('i'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ñ' | 'ń' => out.push('n'),
            'ś' | 'š' | 'ş' => out.push('s'),
            'ź' | 'ž' | 'ż' => out.push('z'),
            'ý' | 'ÿ' => out.push('y'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ß' => out.push_str("ss"),
            // Acentos combinantes soltos.
            '\u{300}'..='\u{36f}' | '\'' | '’' => {}
            c if c.is_alphanumeric() => out.push(c),
            _ if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// Nome e faixas da página de incorporação do Spotify.
fn parse_spotify(html: &str) -> (String, Vec<Item>) {
    for script in html.split("<script").skip(1) {
        let Some(body) = script.split_once('>').and_then(|(_, b)| b.split("</script>").next()) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(body.trim()) else { continue };
        if let Some(entity) = find_entity(&json) {
            let items = entity["trackList"].as_array().into_iter().flatten().filter_map(track).collect();
            let name = entity["name"].as_str().or(entity["title"].as_str()).unwrap_or_default();
            return (name.to_string(), items);
        }
    }
    (String::new(), Vec::new())
}

fn find_entity(v: &Value) -> Option<&Value> {
    if v["trackList"].is_array() {
        return Some(v);
    }
    match v {
        Value::Object(m) => m.values().find_map(find_entity),
        Value::Array(a) => a.iter().find_map(find_entity),
        _ => None,
    }
}

fn track(t: &Value) -> Option<Item> {
    let title = t["title"].as_str().or(t["name"].as_str())?.trim().to_string();
    let artist = match t["artists"].as_array() {
        Some(a) => a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", "),
        // O Spotify separa os nomes com espaço não separável.
        None => t["subtitle"].as_str().unwrap_or_default().replace('\u{a0}', " "),
    };
    let duration = t["duration"].as_i64().unwrap_or(0);
    (!title.is_empty()).then(|| Item {
        title,
        artist,
        // Já veio em segundos e em milissegundos, conforme a versão da página.
        duration_ms: if duration > 30_000 { duration } else { duration * 1000 },
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want() -> Item {
        Item {
            title: "Construção".into(),
            artist: "Chico Buarque".into(),
            duration_ms: 384_000,
            ..Default::default()
        }
    }

    fn got(title: &str, channel: &str, secs: i64) -> Candidate {
        Candidate {
            url: String::new(),
            title: title.into(),
            channel: channel.into(),
            duration_ms: secs * 1000,
        }
    }

    #[test]
    fn scoring_prefers_the_right_recording() {
        let right = score(&want(), &got("Chico Buarque - Construcao", "Chico Buarque", 386));
        let cover = score(&want(), &got("Construção (cover violão)", "Fulano", 200));
        let other = score(&want(), &got("Tutorial de obra", "Canal", 900));
        assert!(right.1 && right.0 > cover.0 && cover.0 > other.0);
        assert!(!other.1, "o que não parece fica para revisão");
        assert!(!cover.1, "título igual com outra duração e outro artista não convence");
    }

    #[test]
    fn fold_ignores_accents_case_and_punctuation() {
        assert_eq!(fold("  São João — (Ao Vivo)!"), "sao joao ao vivo");
        assert_eq!(fold("Don’t"), fold("dont"));
        assert_eq!(fold("日本語"), "日本語");
    }

    #[test]
    fn reads_the_spotify_embed() {
        let html = r#"<html><script>var x=1</script><script id="__NEXT_DATA__" type="application/json">
            {"props":{"pageProps":{"state":{"data":{"entity":{"name":"Minha lista","trackList":[
              {"title":"A","subtitle":"B, C","duration":215000},
              {"title":"D","artists":[{"name":"E"},{"name":"F"}],"duration":180},
              {"title":""}]}}}}}}</script></html>"#
            .replace("B, C", "B,\u{a0}C");
        let (name, items) = parse_spotify(&html);
        assert_eq!(name, "Minha lista");
        let got: Vec<_> =
            items.iter().map(|i| (i.title.as_str(), i.artist.as_str(), i.duration_ms)).collect();
        assert_eq!(got, [("A", "B, C", 215_000), ("D", "E, F", 180_000)]);
        assert_eq!(parse_spotify("<html>").1.len(), 0);
    }

    #[test]
    fn recognises_playlist_links() {
        let sp = |kind, id: &str| Some(Source::Spotify { kind, id: id.into() });
        assert_eq!(parse_source("https://open.spotify.com/playlist/abc123?si=x"), sp("playlist", "abc123"));
        assert_eq!(parse_source("https://open.spotify.com/album/zzz"), sp("album", "zzz"));
        assert_eq!(
            parse_source("https://www.youtube.com/playlist?list=PL1"),
            Some(Source::YouTube("PL1".into()))
        );
        assert_eq!(parse_source("https://example.com"), None);
    }

    #[test]
    fn selection_is_locked_until_matching_ends() {
        let mut s = ImportState::default();
        for (phase, ok) in [
            (Phase::Reading, false),
            (Phase::Matching { done: 1, total: 2 }, false),
            (Phase::Ready, true),
        ] {
            s.phase = phase;
            assert_eq!(s.editable(), ok);
        }
        s.items = vec![
            Item { checked: true, ..want() },
            Item { checked: true, url: "u".into(), ..want() },
            Item { url: "v".into(), ..want() },
        ];
        assert_eq!(s.selected().len(), 1, "marcada sem vídeo não vai para download");
    }

    #[test]
    fn an_update_skips_what_was_seen_and_what_is_already_there() {
        let item = |title: &str, url: &str| Item { title: title.into(), artist: "JENNIE".into(), url: url.into(), ..Default::default() };
        let u = Update {
            playlist: 1,
            known: HashSet::from(["https://y/1".to_string()]),
            have: HashSet::from([song_key("ZEN", "JENNIE")]),
        };
        assert!(u.knows(&item("Qualquer", "https://y/1")), "já mostrado");
        assert!(u.knows(&item("JENNIE - ZEN (Official Video)", "https://y/2")), "já está na playlist");
        assert!(!u.knows(&item("Like JENNIE", "https://y/3")));
    }

    #[test]
    fn deleted_videos_are_skipped() {
        let json = serde_json::json!({"entries":[
            {"id":"1","title":"[Deleted video]"},
            {"id":"2","title":"Ok","channel":"Banda - Topic","duration":61.0}]});
        let got: Vec<_> = entries(&json).collect();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].duration_ms, got[0].url.as_str()), (61_000, "https://www.youtube.com/watch?v=2"));
    }
}
