//! Histórico de escuta: uma linha por vez que uma música tocou, com o tempo que
//! saiu de verdade no alto-falante. É a base da retrospectiva.
//!
//! O nome vai junto na linha, então o registro continua valendo se a música sair
//! da biblioteca. Fica só neste computador.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use rusqlite::params;

use super::import::fold;
use super::library::{Library, now_ms};

/// Menos que isto (um clique e já trocou) não vira registro.
const WORTH_KEEPING_MS: u64 = 1000;

/// A escuta em andamento.
#[derive(Debug)]
pub struct Listening {
    pub track: i64,
    started_at: i64,
    /// Linha no banco, depois da primeira gravação.
    row: Option<i64>,
    ms: u64,
    counted: bool,
    /// Quanto o player já tinha tocado, ao todo, na última conta.
    mark: u64,
}

impl Listening {
    pub fn new(track: i64, heard_ms: u64) -> Self {
        Listening { track, started_at: now_ms(), row: None, ms: 0, counted: false, mark: heard_ms }
    }

    /// Soma o que tocou desde a última conta. `heard_ms` só cresce e não anda em
    /// pausa, então pausar e pular para outro ponto não entram.
    pub fn hear(&mut self, heard_ms: u64) {
        self.ms += heard_ms.saturating_sub(self.mark);
        self.mark = self.mark.max(heard_ms);
    }

    /// Vale como uma reprodução.
    pub fn count(&mut self) {
        self.counted = true;
    }

    pub fn save(&mut self, lib: &Library) {
        if !self.counted && self.ms < WORTH_KEEPING_MS {
            return;
        }
        match self.row {
            Some(row) => lib.update_play(row, self.ms, self.counted),
            None => self.row = lib.add_play(self.track, self.started_at, self.ms, self.counted as i64),
        }
    }
}

impl Library {
    /// Registra uma escuta da faixa `track`. Aqui não se avisa as telas
    /// (`bump`): gravar o tempo ouvido não pode reler a biblioteca toda.
    pub fn add_play(&self, track: i64, at: i64, listened_ms: u64, plays: i64) -> Option<i64> {
        let done = self.conn.execute(
            "INSERT INTO plays (track_id, title, artist, album, played_at, listened_ms, plays) \
             SELECT id, title, artist, album, ?2, ?3, ?4 FROM tracks WHERE id = ?1",
            params![track, at, listened_ms as i64, plays],
        );
        match done {
            Ok(1) => Some(self.conn.last_insert_rowid()),
            Ok(_) => None,
            Err(e) => {
                crate::applog::error(&format!("histórico de escuta: {e}"));
                None
            }
        }
    }

    fn update_play(&self, row: i64, listened_ms: u64, counted: bool) {
        if let Err(e) = self.conn.execute(
            "UPDATE plays SET listened_ms = ?2, plays = ?3 WHERE id = ?1",
            params![row, listened_ms as i64, counted as i64],
        ) {
            crate::applog::error(&format!("histórico de escuta: {e}"));
        }
    }
}

// ----------------------------------------------------------- retrospectiva

/// Quantos entram em cada lista de mais ouvidos.
pub const TOP: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Month { year: i32, month: u32 },
    Year { year: i32 },
}

impl Period {
    pub fn month_of(ms: i64) -> Self {
        let d = Local.timestamp_millis_opt(ms).earliest().unwrap_or_else(Local::now);
        Period::Month { year: d.year(), month: d.month() }
    }

    pub fn year(self) -> i32 {
        match self {
            Period::Month { year, .. } | Period::Year { year } => year,
        }
    }

    /// O período anterior (`-1`) ou o seguinte (`1`).
    pub fn step(self, by: i32) -> Self {
        match self {
            Period::Year { year } => Period::Year { year: year + by },
            Period::Month { year, month } => {
                let n = year * 12 + month as i32 - 1 + by;
                Period::Month { year: n.div_euclid(12), month: n.rem_euclid(12) as u32 + 1 }
            }
        }
    }

    /// Em quantas partes o período se divide no desenho do ritmo: os dias do mês
    /// ou os meses do ano.
    pub fn slots(self) -> usize {
        let Period::Month { year, month } = self else { return 12 };
        let Period::Month { year: ny, month: nm } = self.step(1) else { return 31 };
        NaiveDate::from_ymd_opt(year, month, 1)
            .zip(NaiveDate::from_ymd_opt(ny, nm, 1))
            .map_or(31, |(a, b)| (b - a).num_days() as usize)
    }

    /// A parte do período em que cai o instante `ms` (dia 1 ou janeiro é a 0).
    pub fn slot_of(self, ms: i64) -> Option<usize> {
        let (from, to) = self.bounds();
        if !(from..to).contains(&ms) {
            return None;
        }
        let d = Local.timestamp_millis_opt(ms).earliest()?;
        Some(match self {
            Period::Month { .. } => d.day0(),
            Period::Year { .. } => d.month0(),
        } as usize)
    }

    /// Do primeiro instante ao primeiro do período seguinte, no fuso daqui.
    pub fn bounds(self) -> (i64, i64) {
        let start = |p: Period| {
            let (year, month) = match p {
                Period::Month { year, month } => (year, month),
                Period::Year { year } => (year, 1),
            };
            NaiveDate::from_ymd_opt(year, month, 1)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .and_then(|d| Local.from_local_datetime(&d).earliest())
                .map_or(0, |d| d.timestamp_millis())
        };
        (start(self), start(self.step(1)))
    }
}

/// Uma linha do histórico.
#[derive(Clone, Debug, Default)]
pub struct Play {
    pub track: i64,
    pub at: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub ms: i64,
    pub plays: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub name: String,
    /// Artista da música ou do álbum; vazio se o álbum tem vários.
    pub artist: String,
    pub plays: i64,
    pub ms: i64,
    /// A faixa mais recente com este nome, para poder tocar.
    pub track: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recap {
    pub ms: i64,
    pub plays: i64,
    /// Músicas diferentes que contaram ao menos uma vez.
    pub songs: usize,
    /// Artistas diferentes, também só os que contaram.
    pub artist_count: usize,
    pub tracks: Vec<Top>,
    pub artists: Vec<Top>,
    pub albums: Vec<Top>,
}

/// Soma as escutas que têm a mesma chave; `None` fica de fora da lista.
fn rank(rows: &[Play], key: impl Fn(&Play) -> Option<(String, String, String)>) -> Vec<Top> {
    let mut groups: HashMap<String, Top> = HashMap::new();
    for r in rows {
        let Some((key, name, artist)) = key(r) else { continue };
        let g = groups.entry(key).or_insert_with(|| Top {
            name: name.clone(),
            artist: artist.clone(),
            plays: 0,
            ms: 0,
            track: r.track,
        });
        if fold(&g.artist) != fold(&artist) {
            g.artist.clear();
        }
        g.plays += r.plays;
        g.ms += r.ms;
        g.track = r.track;
    }
    let mut list: Vec<Top> = groups.into_values().filter(|t| t.plays > 0).collect();
    list.sort_by(|a, b| (b.plays, b.ms, &a.name).cmp(&(a.plays, a.ms, &b.name)));
    list
}

pub fn summarize(rows: &[Play]) -> Recap {
    let counted: HashSet<(String, String)> =
        rows.iter().filter(|r| r.plays > 0).map(|r| (fold(&r.title), fold(&r.artist))).collect();
    let mut tracks = rank(rows, |r| {
        Some((format!("{}\0{}", fold(&r.title), fold(&r.artist)), r.title.clone(), r.artist.clone()))
    });
    let mut artists = rank(rows, |r| {
        (!r.artist.is_empty()).then(|| (fold(&r.artist), r.artist.clone(), r.artist.clone()))
    });
    let mut albums = rank(rows, |r| {
        (!r.album.is_empty()).then(|| (fold(&r.album), r.album.clone(), r.artist.clone()))
    });
    let artist_count = artists.len();
    for list in [&mut tracks, &mut artists, &mut albums] {
        list.truncate(TOP);
    }
    Recap {
        ms: rows.iter().map(|r| r.ms).sum(),
        plays: rows.iter().map(|r| r.plays).sum(),
        songs: counted.len(),
        artist_count,
        tracks,
        artists,
        albums,
    }
}

/// Quanto se ouviu em cada parte do período.
pub fn rhythm(rows: &[Play], period: Period) -> Vec<i64> {
    let mut out = vec![0; period.slots()];
    for r in rows {
        if let Some(slot) = period.slot_of(r.at).and_then(|i| out.get_mut(i)) {
            *slot += r.ms;
        }
    }
    out
}

/// As músicas do período, da mais ouvida para a menos.
pub fn favourites(rows: &[Play], max: usize) -> Vec<i64> {
    let mut sum: HashMap<i64, (i64, i64)> = HashMap::new();
    for r in rows {
        let s = sum.entry(r.track).or_default();
        s.0 += r.plays;
        s.1 += r.ms;
    }
    let mut list: Vec<(i64, (i64, i64))> = sum.into_iter().filter(|x| x.1.0 > 0).collect();
    list.sort_by_key(|(id, s)| (std::cmp::Reverse(*s), *id));
    list.into_iter().take(max).map(|x| x.0).collect()
}

/// Um mês com escutas, para a máquina do tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub period: Period,
    pub ms: i64,
    pub tracks: Vec<i64>,
}

/// Os meses com o que ouvir de novo, do mais novo ao mais antigo. O atual fica fora:
/// ainda não é lembrança.
pub fn months(rows: &[Play], now_ms: i64) -> Vec<Month> {
    let mut by: std::collections::BTreeMap<(i32, u32), Vec<Play>> = Default::default();
    for r in rows {
        if let Period::Month { year, month } = Period::month_of(r.at) {
            by.entry((year, month)).or_default().push(r.clone());
        }
    }
    let now = Period::month_of(now_ms);
    let list = by.into_iter().rev().map(|((year, month), rows)| Month {
        period: Period::Month { year, month },
        ms: rows.iter().map(|r| r.ms).sum(),
        tracks: favourites(&rows, 50),
    });
    list.filter(|m| m.period != now && !m.tracks.is_empty()).collect()
}

/// O que se ouvia nesta época do ano, no ano mais recente que tenha algo: 10 dias
/// para cada lado da data de hoje.
pub fn this_time(rows: &[Play], now_ms: i64) -> Option<(i32, Vec<i64>)> {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let today = Local.timestamp_millis_opt(now_ms).earliest()?;
    (1..=20).find_map(|back| {
        let then = today.date_naive().checked_sub_months(chrono::Months::new(12 * back))?;
        let at = Local.from_local_datetime(&then.and_hms_opt(12, 0, 0)?).earliest()?.timestamp_millis();
        let near: Vec<Play> = rows.iter().filter(|r| (r.at - at).abs() <= 10 * DAY).cloned().collect();
        let ids = favourites(&near, 50);
        (ids.len() >= 5).then_some((then.year(), ids))
    })
}

impl Library {
    pub fn plays_between(&self, from: i64, to: i64) -> Vec<Play> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT track_id, title, artist, album, listened_ms, plays, played_at FROM plays \
             WHERE played_at >= ?1 AND played_at < ?2 ORDER BY played_at, id",
        ) else {
            return Vec::new();
        };
        stmt.query_map([from, to], |r| {
            Ok(Play {
                track: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                album: r.get(3)?,
                ms: r.get(4)?,
                plays: r.get(5)?,
                at: r.get(6)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Quando o histórico começa.
    pub fn first_play_at(&self) -> Option<i64> {
        self.conn.query_row("SELECT MIN(played_at) FROM plays", [], |r| r.get(0)).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn lib() -> (Library, i64) {
        let lib = Library::in_memory();
        let t = NewTrack { title: "Um".into(), artist: "Banda".into(), path: "/m/1".into(), ..Default::default() };
        let id = lib.add_track(&t).unwrap().0;
        (lib, id)
    }

    #[test]
    fn past_months_and_this_time_of_the_year() {
        let at = |y: i32, m: u32, d: u32| Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap().timestamp_millis();
        let play = |track: i64, at: i64, plays: i64| Play { track, at, plays, ms: 1000, ..Default::default() };
        let mut rows = vec![play(1, at(2025, 3, 2), 1), play(2, at(2025, 3, 9), 3), play(9, at(2026, 3, 1), 4)];
        let m = months(&rows, at(2026, 3, 5));
        assert_eq!(m.len(), 1, "o mês de agora fica fora");
        assert_eq!((m[0].period, m[0].tracks.as_slice()), (Period::Month { year: 2025, month: 3 }, [2, 1].as_slice()));
        assert_eq!(this_time(&rows, at(2026, 3, 5)), None, "duas músicas são pouco");
        rows.extend((10..14).map(|i| play(i, at(2025, 3, 1), 1)));
        assert_eq!(this_time(&rows, at(2026, 3, 5)).map(|x| (x.0, x.1.len())), Some((2025, 6)));
    }

    fn rows(lib: &Library) -> Vec<(String, String, i64, i64)> {
        lib.conn
            .prepare("SELECT title, artist, listened_ms, plays FROM plays ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .flatten()
            .collect()
    }

    #[test]
    fn keeps_only_what_was_heard_in_a_single_row() {
        let (lib, id) = lib();
        let mut l = Listening::new(id, 5_000);
        l.hear(5_400);
        l.save(&lib);
        assert!(rows(&lib).is_empty(), "um clique e já trocou");
        l.hear(17_000);
        l.save(&lib);
        // Pausado: o contador do player não anda.
        l.hear(17_000);
        l.save(&lib);
        l.hear(45_000);
        l.count();
        l.save(&lib);
        assert_eq!(rows(&lib), [("Um".into(), "Banda".into(), 40_000, 1)]);
    }

    #[test]
    fn periods_walk_across_years_and_cover_whole_months() {
        let jan = Period::Month { year: 2027, month: 1 };
        assert_eq!(jan.step(-1), Period::Month { year: 2026, month: 12 });
        assert_eq!(jan.step(-1).step(1), jan);
        assert_eq!(Period::Year { year: 2026 }.step(1), Period::Year { year: 2027 });
        let (from, to) = jan.step(-1).bounds();
        assert_eq!(to, jan.bounds().0);
        assert_eq!((to - from) / (24 * 60 * 60 * 1000), 31);
        assert_eq!(Period::month_of(from), jan.step(-1));
        assert_eq!(Period::month_of(to - 1), jan.step(-1));
    }

    #[test]
    fn the_recap_counts_time_and_ranks_by_plays() {
        let row = |title: &str, artist: &str, album: &str, ms, plays| Play {
            track: 1,
            at: 0,
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            ms,
            plays,
        };
        let rows = [
            row("Um", "Banda", "Disco", 100, 1),
            row("um", "BANDA", "Disco", 100, 1),
            row("Dois", "Banda", "Disco", 300, 1),
            row("Três", "Outra", "Disco", 900, 0),
            row("Solta", "", "", 50, 3),
        ];
        let r = summarize(&rows);
        assert_eq!((r.ms, r.plays, r.songs), (1450, 6, 3));
        let names = |l: &[Top]| l.iter().map(|t| (t.name.clone(), t.plays)).collect::<Vec<_>>();
        assert_eq!(names(&r.tracks), [("Solta".into(), 3), ("Um".into(), 2), ("Dois".into(), 1)]);
        assert_eq!(names(&r.artists), [("Banda".into(), 3)], "quem só foi pulado não entra");
        assert_eq!(names(&r.albums), [("Disco".into(), 3)]);
        assert_eq!(r.artist_count, 1);
        assert_eq!(r.albums[0].artist, "", "álbum de vários artistas");
    }

    #[test]
    fn the_rhythm_has_one_slot_per_day_or_month() {
        assert_eq!(Period::Month { year: 2028, month: 2 }.slots(), 29);
        assert_eq!(Period::Month { year: 2026, month: 12 }.slots(), 31);
        assert_eq!(Period::Year { year: 2026 }.slots(), 12);
        let march = Period::Month { year: 2027, month: 3 };
        let (from, to) = march.bounds();
        let day = 24 * 60 * 60 * 1000;
        let play = |at, ms| Play { at, ms, ..Default::default() };
        let rows = [play(from, 10), play(from + day / 2, 5), play(from + 2 * day, 7), play(to, 99)];
        let by_day = rhythm(&rows, march);
        assert_eq!((by_day.len(), by_day[0], by_day[1], by_day[2]), (31, 15, 0, 7));
        assert_eq!(by_day.iter().sum::<i64>(), 22, "o mês seguinte fica de fora");
        assert_eq!(rhythm(&rows, Period::Year { year: 2027 })[2], 22);
    }

    #[test]
    fn plays_are_read_by_period() {
        let (lib, id) = lib();
        assert_eq!(lib.first_play_at(), None);
        for at in [10, 20, 30] {
            lib.add_play(id, at, 1_000, 1);
        }
        assert_eq!(lib.plays_between(20, 30).len(), 1);
        assert_eq!(lib.first_play_at(), Some(10));
    }

    #[test]
    fn survives_the_song_leaving_the_library_and_follows_its_tags() {
        let (lib, id) = lib();
        lib.add_play(id, 1, 2_000, 1);
        lib.update_tags("/m/1", "Novo nome", "Banda", "");
        lib.remove_track(id);
        assert_eq!(rows(&lib), [("Novo nome".into(), "Banda".into(), 2_000, 1)]);
        assert_eq!(lib.add_play(id, 2, 2_000, 1), None, "faixa que não existe não entra");
    }
}
