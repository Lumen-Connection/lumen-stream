//! O que se busca na internet, sempre a pedido e com a opção ligada: letras no
//! LRCLIB, dados no MusicBrainz e, com uma chave, o nome pelo som no AcoustID.
//!
//! Nada identifica a pessoa: vai o nome da música, o artista, a duração ou a
//! impressão digital do som. Cada serviço tem o ritmo que ele pede.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::analysis;
use super::facts::Credit;
use super::import::fold;
use super::titles;

const USER_AGENT: &str =
    concat!("Volumen/", env!("CARGO_PKG_VERSION"), " ( https://github.com/Lumen-Connection/lumen-stream )");
/// Quanto a gravação achada pode diferir da que se tem.
const SAME_MS: i64 = 5_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Sem internet, ou o serviço não respondeu.
    Offline,
    /// O serviço pediu para parar por agora.
    Busy,
    BadKey,
}

struct Pace {
    every: Duration,
    last: Mutex<Option<Instant>>,
}

impl Pace {
    const fn new(ms: u64) -> Self {
        Pace { every: Duration::from_millis(ms), last: Mutex::new(None) }
    }

    /// Espera a vez. A vez é marcada antes de esperar: dois pedidos nunca caem juntos.
    async fn turn(&self) {
        let wait = {
            let mut last = self.last.lock().unwrap();
            let now = Instant::now();
            let at = last.map_or(now, |l| (l + self.every).max(now));
            *last = Some(at);
            at - now
        };
        tokio::time::sleep(wait).await;
    }
}

/// MusicBrainz recusa tudo de quem passa de um por segundo.
static MUSICBRAINZ: Pace = Pace::new(1_100);
static LRCLIB: Pace = Pace::new(700);
static ACOUSTID: Pace = Pace::new(400);

pub struct Online {
    http: reqwest::Client,
}

impl Online {
    pub fn new() -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Online { http })
    }

    /// `None` = o serviço respondeu que não tem.
    async fn json(&self, pace: &Pace, url: &str, query: &[(&str, &str)]) -> Result<Option<Value>, Fail> {
        for again in [true, true, false] {
            pace.turn().await;
            let sent = self.http.get(address(url, query)).send().await;
            let r = match sent {
                Ok(r) => r,
                Err(_) if again => continue,
                Err(_) => return Err(Fail::Offline),
            };
            match r.status().as_u16() {
                200 => {
                    let text = r.text().await.map_err(|_| Fail::Offline)?;
                    return serde_json::from_str(&text).map(Some).map_err(|_| Fail::Offline);
                }
                400 | 404 => return Ok(r.text().await.ok().and_then(|t| serde_json::from_str(&t).ok()).filter(|v: &Value| v["status"] == "error")),
                429 | 500..=599 if again => {
                    let asked = r.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
                    // Um pouco além do pedido, e nunca igual: quem parou junto não volta junto.
                    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
                    let extra = clock as u64;
                    tokio::time::sleep(Duration::from_millis(asked.unwrap_or(3).min(60) * 1000 + extra)).await;
                }
                429 | 500..=599 => return Err(Fail::Busy),
                _ => return Err(Fail::Offline),
            }
        }
        Err(Fail::Busy)
    }

    pub async fn lyrics(&self, title: &str, artist: &str, duration_ms: i64) -> Result<Option<String>, Fail> {
        let (title, artist) = titles::clean(title, artist);
        if title.is_empty() || artist.is_empty() {
            return Ok(None);
        }
        let secs = (duration_ms as f64 / 1000.0).round().to_string();
        let exact = [("track_name", title.as_str()), ("artist_name", &artist), ("duration", &secs)];
        if let Some(v) = self.json(&LRCLIB, "https://lrclib.net/api/get", &exact).await? {
            if let Some(text) = lyric_text(&v) {
                return Ok(Some(text));
            }
        }
        let first = artist.split([',', '&', ';']).next().unwrap_or(&artist).trim();
        let wide = [("track_name", title.as_str()), ("artist_name", first)];
        let found = self.json(&LRCLIB, "https://lrclib.net/api/search", &wide).await?;
        Ok(found.and_then(|v| pick_lyrics(&v, &title, first, duration_ms)))
    }

    /// Procura a gravação pelo nome e completa os dados dela.
    pub async fn song(&self, title: &str, artist: &str, duration_ms: i64) -> Result<Option<Found>, Fail> {
        let (title, artist) = titles::clean(title, artist);
        if title.is_empty() || artist.is_empty() {
            return Ok(None);
        }
        let quoted = |s: &str| s.replace(['\\', '"'], " ");
        let first = artist.split([',', '&', ';']).next().unwrap_or(&artist).trim();
        let query = format!("recording:\"{}\" AND artist:\"{}\"", quoted(&title), quoted(first));
        let q = [("query", query.as_str()), ("fmt", "json"), ("limit", "25")];
        let Some(v) = self.json(&MUSICBRAINZ, "https://musicbrainz.org/ws/2/recording", &q).await? else { return Ok(None) };
        let Some(mut found) = pick_recording(&v, &title, first, duration_ms) else { return Ok(None) };
        self.complete(&mut found).await?;
        Ok(Some(found))
    }

    /// Descobre que gravação é pelo som.
    pub async fn by_sound(&self, key: &str, print: &Print, title: &str) -> Result<Option<Found>, Fail> {
        let secs = print.secs.to_string();
        let q = [("client", key), ("meta", "recordings"), ("duration", &secs), ("fingerprint", &print.code)];
        let Some(v) = self.json(&ACOUSTID, "https://api.acoustid.org/v2/lookup", &q).await? else { return Ok(None) };
        if v["status"] == "error" {
            return if v["error"]["code"].as_i64() == Some(4) { Err(Fail::BadKey) } else { Ok(None) };
        }
        let Some((id, score)) = pick_print(&v, title) else { return Ok(None) };
        let mut found = Found { mbid: id, sure: score > 0.85, by_sound: true, ..Default::default() };
        self.complete(&mut found).await?;
        Ok(Some(found).filter(|f| !f.title.is_empty()))
    }

    async fn complete(&self, f: &mut Found) -> Result<(), Fail> {
        let url = format!("https://musicbrainz.org/ws/2/recording/{}", f.mbid);
        let q = [("inc", "artist-credits+releases+release-groups+media+genres+artist-rels+work-rels+work-level-rels"), ("fmt", "json")];
        if let Some(v) = self.json(&MUSICBRAINZ, &url, &q).await? {
            fill(f, &v);
        }
        Ok(())
    }
}

fn address(url: &str, query: &[(&str, &str)]) -> String {
    let code = |s: &str| -> String {
        s.bytes()
            .map(|b| match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'+' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    // O `+` só é separador no `inc` do MusicBrainz; no resto é um mais de verdade.
    let pair = |(k, v): &(&str, &str)| format!("{k}={}", if *k == "inc" { code(v) } else { code(v).replace('+', "%2B") });
    format!("{url}?{}", query.iter().map(pair).collect::<Vec<_>>().join("&"))
}

// --------------------------------------------------------------------- letra

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}

fn lyric_text(v: &Value) -> Option<String> {
    [&v["syncedLyrics"], &v["plainLyrics"]].into_iter().map(text).find(|s| !s.is_empty()).map(str::to_string)
}

fn pick_lyrics(list: &Value, title: &str, artist: &str, duration_ms: i64) -> Option<String> {
    let far = |v: &Value| ((v["duration"].as_f64().unwrap_or(0.0) * 1000.0) as i64 - duration_ms).abs();
    let mut hits: Vec<&Value> = list
        .as_array()?
        .iter()
        .filter(|v| same_name(text(&v["trackName"]), title) && fold(text(&v["artistName"])).contains(&fold(artist)))
        .filter(|v| duration_ms == 0 || far(v) <= SAME_MS)
        .filter(|v| lyric_text(v).is_some())
        .collect();
    hits.sort_by_key(|v| (text(&v["syncedLyrics"]).is_empty(), far(v)));
    hits.first().and_then(|v| lyric_text(v))
}

/// O mesmo nome, sem o que vem entre parênteses.
fn same_name(a: &str, b: &str) -> bool {
    let bare = |s: &str| fold(s.split(['(', '[']).next().unwrap_or(s)).trim().to_string();
    let (x, y) = (bare(a), bare(b));
    !x.is_empty() && x == y
}

// --------------------------------------------------------------------- dados

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: i64,
    pub genre: String,
    pub credits: Vec<Credit>,
    /// Nome, artista e duração batem. Sem isto, a pessoa é quem marca.
    pub sure: bool,
    pub by_sound: bool,
}

fn credit_line(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|a| format!("{}{}", a["name"].as_str().unwrap_or_default(), a["joinphrase"].as_str().unwrap_or_default()))
        .collect::<String>()
        // O hífen especial do MusicBrainz não casa com o que as pessoas digitam.
        .replace('\u{2010}', "-")
        .trim()
        .to_string()
}

fn year(v: &Value) -> i64 {
    text(v).get(..4).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Quanto menor, melhor o disco para dar nome ao álbum: o de estúdio, o primeiro.
fn release_rank(r: &Value) -> (bool, usize, bool, i64, String) {
    let g = &r["release-group"];
    let kind = match text(&g["primary-type"]) {
        "Album" => 0,
        "EP" => 1,
        "Single" => 2,
        _ => 3,
    };
    let extra = g["secondary-types"].as_array().is_some_and(|a| !a.is_empty());
    let y = year(&g["first-release-date"]).max(0);
    let y = if y > 0 { y } else { year(&r["date"]) };
    (extra, kind, text(&r["status"]) != "Official", if y > 0 { y } else { 9999 }, text(&r["title"]).to_string())
}

fn best_release(v: &Value) -> Option<&Value> {
    v["releases"].as_array()?.iter().min_by_key(|r| release_rank(r))
}

fn pick_recording(v: &Value, title: &str, artist: &str, duration_ms: i64) -> Option<Found> {
    let live = |s: &str| fold(s).split(' ').any(|w| w == "live" || w == "vivo");
    let wanted_live = live(title);
    let mut hits: Vec<(i64, Found)> = v["recordings"]
        .as_array()?
        .iter()
        .filter(|r| r["score"].as_i64().unwrap_or(0) >= 80)
        .filter_map(|r| {
            let line = credit_line(&r["artist-credit"]);
            let name = same_name(text(&r["title"]), title);
            let who = fold(&line).contains(&fold(artist));
            if !name || !who {
                return None;
            }
            let length = r["length"].as_i64().unwrap_or(0);
            let off = if length > 0 && duration_ms > 0 { (length - duration_ms).abs() } else { SAME_MS + 1 };
            let rank = best_release(r).map(release_rank);
            let mut bad = off.min(60_000) / 250;
            bad += if off > SAME_MS { 60 } else { 0 };
            bad += rank.as_ref().map_or(40, |x| i64::from(x.0) * 25 + x.1 as i64 * 4 + i64::from(x.2) * 10);
            bad += if live(text(&r["disambiguation"])) != wanted_live { 50 } else { 0 };
            let sure = off <= SAME_MS && rank.is_some();
            Some((bad, Found { mbid: text(&r["id"]).to_string(), sure, ..Default::default() }))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.mbid.cmp(&b.1.mbid)));
    hits.into_iter().next().map(|x| x.1).filter(|f| !f.mbid.is_empty())
}

fn fill(f: &mut Found, v: &Value) {
    f.title = text(&v["title"]).to_string();
    f.artist = credit_line(&v["artist-credit"]);
    f.year = year(&v["first-release-date"]);
    let release = best_release(v);
    if let Some(r) = release {
        f.album = text(&r["title"]).to_string();
        let who = credit_line(&r["artist-credit"]);
        f.album_artist = if who.is_empty() { credit_line(&r["release-group"]["artist-credit"]) } else { who };
        let first = year(&r["release-group"]["first-release-date"]);
        // Coletânea nova de música antiga: o ano é o da gravação.
        if f.year == 0 || (first > 0 && first < f.year) {
            f.year = first;
        }
    }
    let by_votes = |list: &Value| -> Option<String> {
        let g = list.as_array()?.iter().max_by_key(|g| g["count"].as_i64().unwrap_or(0))?;
        Some(text(&g["name"]).to_string()).filter(|s| !s.is_empty())
    };
    let artist_genres = v["artist-credit"].as_array().and_then(|a| a.first()).map(|a| &a["artist"]["genres"]);
    f.genre = by_votes(&v["genres"])
        .or_else(|| by_votes(&release?["release-group"]["genres"]))
        .or_else(|| by_votes(artist_genres?))
        .map(|s| capital(&s))
        .unwrap_or_default();
    f.credits = credits(v);
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn credits(v: &Value) -> Vec<Credit> {
    let mut out: Vec<Credit> = Vec::new();
    let mut add = |role: &str, who: &Value| {
        let c = Credit { role: role.to_string(), name: text(&who["name"]).replace('\u{2010}', "-") };
        if !c.name.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    };
    let list = |v: &Value| v["relations"].as_array().cloned().unwrap_or_default();
    for r in list(v) {
        match text(&r["target-type"]) {
            "work" => {
                for w in list(&r["work"]) {
                    if matches!(text(&w["type"]), "composer" | "lyricist" | "writer" | "arranger" | "librettist") {
                        add(text(&w["type"]), &w["artist"]);
                    }
                }
            }
            "artist" => {
                let role = text(&r["type"]);
                let what = r["attributes"].as_array().and_then(|a| a.first()).map(text).unwrap_or_default();
                // "instrument" sozinho não diz nada: vale o instrumento.
                add(if role == "instrument" && !what.is_empty() { what } else { role }, &r["artist"]);
            }
            _ => {}
        }
    }
    out
}

// ----------------------------------------------------------------------- som

/// Impressão digital do som, no formato do AcoustID.
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub code: String,
    pub secs: i64,
}

pub fn fingerprint(ffmpeg: &Path, path: &Path, duration_ms: i64) -> Option<Print> {
    use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};
    // Os dois primeiros minutos são o que o AcoustID compara.
    let x = analysis::decode(ffmpeg, path, 11_025, 120)?;
    let pcm: Vec<i16> = x.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let config = Configuration::preset_test2();
    let mut p = Fingerprinter::new(&config);
    p.start(11_025, 1).ok()?;
    p.consume(&pcm);
    p.finish();
    let raw = FingerprintCompressor::from(&config).compress(p.fingerprint());
    let secs = if duration_ms > 0 { duration_ms / 1000 } else { x.len() as i64 / 11_025 };
    Some(Print { code: base64url(&raw), secs })
}

fn base64url(raw: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(raw.len() * 4 / 3 + 3);
    for c in raw.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

/// A gravação mais provável. Havendo empate, a que tem o nome que já se conhece.
fn pick_print(v: &Value, title: &str) -> Option<(String, f64)> {
    let mut best: Option<(f64, String, f64)> = None;
    for r in v["results"].as_array()? {
        let score = r["score"].as_f64().unwrap_or(0.0);
        if score < 0.5 {
            continue;
        }
        for rec in r["recordings"].as_array().into_iter().flatten() {
            let id = text(&rec["id"]);
            let bonus = if same_name(text(&rec["title"]), title) { 0.2 } else { 0.0 };
            if !id.is_empty() && best.as_ref().is_none_or(|b| score + bonus > b.0) {
                best = Some((score + bonus, id.to_string(), score));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn addresses_escape_what_people_type() {
        let a = address("https://x/y", &[("query", "a \"ç\" + b"), ("inc", "a+b")]);
        assert_eq!(a, "https://x/y?query=a%20%22%C3%A7%22%20%2B%20b&inc=a+b");
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!((base64url(b"M"), base64url(b"Ma"), base64url(b"Man")), ("TQ".into(), "TWE".into(), "TWFu".into()));
assert_eq!(base64url(&[0xff, 0xef, 0xbe]), "_---");
    }

    #[test]
    fn synced_lyrics_of_the_right_length_win() {
        let list = json!([
            {"trackName":"Canção","artistName":"Banda","duration":300.0,"syncedLyrics":"[00:01.00]longa"},
            {"trackName":"Canção","artistName":"Banda","duration":200.0,"plainLyrics":"sem tempo"},
            {"trackName":"Cancao (Remaster)","artistName":"Banda & Outra","duration":202.0,"syncedLyrics":"[00:01.00]certa"},
            {"trackName":"Outra","artistName":"Banda","duration":200.0,"syncedLyrics":"[00:01.00]errada"}
        ]);
        assert_eq!(pick_lyrics(&list, "Canção", "Banda", 200_000).unwrap(), "[00:01.00]certa");
        assert_eq!(pick_lyrics(&list, "Canção", "Ninguém", 200_000), None);
    }

    fn recording(id: &str, length: i64, note: &str, extra: &[&str]) -> Value {
        json!({"id":id,"score":100,"title":"Um","length":length,"disambiguation":note,
               "artist-credit":[{"name":"A","joinphrase":" & "},{"name":"B"}],
               "releases":[{"title":"Disco","date":"1990","status":"Official",
                            "release-group":{"primary-type":"Album","secondary-types":extra}}]})
    }

    #[test]
    fn the_studio_recording_with_the_right_length_is_picked() {
        let v = json!({"recordings":[
            recording("coletanea", 200_000, "", &["Compilation"]),
            recording("ao-vivo", 200_000, "live, 1991", &[]),
            recording("estudio", 201_000, "", &[]),
            recording("longa", 400_000, "", &[]),
        ]});
        let f = pick_recording(&v, "Um", "A", 200_000).unwrap();
        assert_eq!((f.mbid.as_str(), f.sure), ("estudio", true));
        let only = json!({"recordings":[recording("longa", 400_000, "", &[])]});
        assert!(!pick_recording(&only, "Um", "A", 200_000).unwrap().sure, "duração longe: a pessoa confere");
        assert_eq!(pick_recording(&v, "Dois", "A", 200_000), None);
    }

    #[test]
    fn details_fill_album_year_genre_and_credits() {
        let mut f = Found::default();
        fill(&mut f, &json!({
            "title":"Um","first-release-date":"2005-01-01","genres":[],
            "artist-credit":[{"name":"a\u{2010}ha","artist":{"genres":[{"name":"synth-pop","count":3},{"name":"pop","count":1}]}}],
            "releases":[
                {"title":"Coletânea","status":"Official","date":"2001","release-group":{"primary-type":"Album","secondary-types":["Compilation"]}},
                {"title":"Primeiro","status":"Official","date":"1986","artist-credit":[{"name":"a\u{2010}ha"}],
                 "release-group":{"primary-type":"Album","secondary-types":[],"first-release-date":"1985-06-01","genres":[]}}],
            "relations":[
                {"type":"producer","target-type":"artist","attributes":[],"artist":{"name":"P"}},
                {"type":"instrument","target-type":"artist","attributes":["guitar"],"artist":{"name":"G"}},
                {"type":"performance","target-type":"work","work":{"relations":[
                    {"type":"composer","artist":{"name":"C"}},{"type":"based on"}]}}]
        }));
        assert_eq!((f.album.as_str(), f.album_artist.as_str(), f.artist.as_str(), f.year), ("Primeiro", "a-ha", "a-ha", 1985));
        assert_eq!(f.genre, "Synth-pop");
        let got: Vec<(&str, &str)> = f.credits.iter().map(|c| (c.role.as_str(), c.name.as_str())).collect();
        assert_eq!(got, [("producer", "P"), ("guitar", "G"), ("composer", "C")]);
    }

    #[test]
    fn the_known_title_breaks_ties_between_prints() {
        let v = json!({"status":"ok","results":[
            {"score":0.9,"recordings":[{"id":"x","title":"Nada a ver"},{"id":"y","title":"Um"}]},
            {"score":0.3,"recordings":[{"id":"z","title":"Um"}]}]});
        assert_eq!(pick_print(&v, "Um"), Some(("y".into(), 0.9)));
        assert_eq!(pick_print(&json!({"results":[]}), "Um"), None);
    }

    /// Usa a internet, com uma música conhecida: `cargo test -- --ignored asks_the_real`.
    #[tokio::test]
    #[ignore]
    async fn asks_the_real_services() {
        let net = Online::new().unwrap();
        let (l, s) = tokio::join!(net.lyrics("Take On Me", "a-ha", 225_000), net.song("Take On Me (Official Video)", "a-ha", 225_000));
        assert!(l.unwrap().unwrap().starts_with('['));
        let s = s.unwrap().unwrap();
        println!("{s:?}");
        assert!(s.year == 1984 || s.year == 1985, "{s:?}");
    }
}
