//! Playlists automáticas criadas pela pessoa: um conjunto de regras avaliado na
//! hora. Como as de fábrica (`smart`), não são gravadas como playlist nem vão para
//! o celular.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::artists::{self, Index};
use super::import::fold;
use super::library::{Library, Track, bump, now_ms};

const DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Field {
    Genre,
    Artist,
    Album,
    Title,
    Year,
    Bpm,
    Minutes,
    Plays,
    /// Dias desde a última vez.
    Played,
    /// Dias desde que entrou.
    Added,
    Liked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    Contains,
    Lacks,
    AtLeast,
    AtMost,
    /// Nos últimos N dias.
    Within,
    /// Há mais de N dias, ou nunca.
    Before,
    Yes,
    No,
}

impl Field {
    pub const ALL: [Field; 11] = [
        Field::Genre, Field::Artist, Field::Album, Field::Title, Field::Year, Field::Bpm, Field::Minutes,
        Field::Plays, Field::Played, Field::Added, Field::Liked,
    ];

    pub fn ops(self) -> &'static [Op] {
        match self {
            Field::Genre | Field::Artist | Field::Album | Field::Title => &[Op::Contains, Op::Lacks],
            Field::Year | Field::Bpm | Field::Minutes | Field::Plays => &[Op::AtLeast, Op::AtMost],
            Field::Played | Field::Added => &[Op::Within, Op::Before],
            Field::Liked => &[Op::Yes, Op::No],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    #[serde(default)]
    pub value: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Newest,
    MostPlayed,
    /// A que espera há mais tempo primeiro.
    Oldest,
    Title,
    /// Muda a cada dia, não a cada quadro.
    Shuffled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleSet {
    /// Todas as regras, ou qualquer uma.
    pub all: bool,
    pub rules: Vec<Rule>,
    pub order: Order,
    /// 0 = sem limite.
    pub limit: usize,
}

impl Default for RuleSet {
    fn default() -> Self {
        RuleSet {
            all: true,
            rules: vec![Rule { field: Field::Genre, op: Op::Contains, value: String::new() }],
            order: Order::Newest,
            limit: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RulePlaylist {
    pub id: i64,
    pub name: String,
    pub set: RuleSet,
}

impl Rule {
    /// Falta dizer o quê: não filtra nada até ser preenchida.
    pub fn blank(&self) -> bool {
        self.field != Field::Liked && self.value.trim().is_empty()
    }

    fn accepts(&self, t: &Track, artists: &Index, now: i64) -> bool {
        let n = self.value.trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
        let text = |hay: &str| {
            let has = fold(hay).contains(&fold(&self.value));
            if self.op == Op::Lacks { !has } else { has }
        };
        // Ano e BPM desconhecidos não entram nem em "até".
        let number = |v: f64, known: bool| known && if self.op == Op::AtMost { v <= n } else { v >= n };
        let days = |at: i64| {
            let recent = at > 0 && at >= now - (n * DAY as f64) as i64;
            if self.op == Op::Before { !recent } else { recent }
        };
        match self.field {
            Field::Genre => text(&t.genre),
            Field::Album => text(&t.album),
            Field::Title => text(&t.title),
            Field::Artist => {
                let who = artists.of(t.id).join(" ");
                text(&format!("{who} {}", t.artist))
            }
            Field::Year => number(t.year as f64, t.year > 0),
            Field::Bpm => number(t.bpm as f64, t.bpm > 0),
            Field::Minutes => number(t.duration_ms as f64 / 60_000.0, t.duration_ms > 0),
            Field::Plays => number(t.play_count as f64, true),
            Field::Played => days(t.last_played_at),
            Field::Added => days(t.added_at),
            Field::Liked => t.liked == (self.op != Op::No),
        }
    }
}

impl RuleSet {
    pub fn ids(&self, tracks: &[Track], artists: &Index, now: i64) -> Vec<i64> {
        let rules: Vec<&Rule> = self.rules.iter().filter(|r| !r.blank()).collect();
        // Sem regra nenhuma seria a biblioteca inteira, que já tem a tela dela.
        if rules.is_empty() {
            return Vec::new();
        }
        let mut list: Vec<&Track> = tracks
            .iter()
            .filter(|t| !t.missing)
            .filter(|t| {
                let mut hits = rules.iter().map(|r| r.accepts(t, artists, now));
                if self.all { hits.all(|x| x) } else { hits.any(|x| x) }
            })
            .collect();
        match self.order {
            Order::Newest => list.sort_by_key(|t| (-t.added_at, -t.id)),
            Order::MostPlayed => list.sort_by_key(|t| (-t.play_count, -t.last_played_at, t.id)),
            Order::Oldest => list.sort_by_key(|t| (t.last_played_at, t.id)),
            Order::Title => list.sort_by_cached_key(|t| (artists::key(&t.title), t.id)),
            Order::Shuffled => list.sort_by_key(|t| super::radio::noise(t.id, now / DAY)),
        }
        if self.limit > 0 {
            list.truncate(self.limit);
        }
        list.iter().map(|t| t.id).collect()
    }
}

impl Library {
    pub fn rule_playlists(&self) -> Vec<RulePlaylist> {
        let Ok(mut s) = self.conn.prepare("SELECT id, name, rules FROM rule_playlists ORDER BY name COLLATE NOCASE") else {
            return Vec::new();
        };
        s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map(|rows| {
                rows.flatten()
                    // De uma versão mais nova pode vir regra que esta não conhece.
                    .filter_map(|(id, name, s)| Some(RulePlaylist { id, name, set: serde_json::from_str(&s).ok()? }))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `id` 0 cria.
    pub fn save_rule_playlist(&self, p: &RulePlaylist) -> i64 {
        let json = serde_json::to_string(&p.set).unwrap_or_default();
        let done = if p.id == 0 {
            self.conn.execute(
                "INSERT INTO rule_playlists (name, rules, created_at) VALUES (?1, ?2, ?3)",
                params![p.name, json, now_ms()],
            )
        } else {
            self.conn.execute("UPDATE rule_playlists SET name = ?1, rules = ?2 WHERE id = ?3", params![p.name, json, p.id])
        };
        if let Err(e) = done {
            crate::applog::error(&format!("playlist por regras: {e}"));
        }
        let id = if p.id == 0 { self.conn.last_insert_rowid() } else { p.id };
        bump();
        id
    }

    pub fn delete_rule_playlist(&self, id: i64) {
        self.conn.execute("DELETE FROM rule_playlists WHERE id = ?1", [id]).ok();
        bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000 * DAY;

    fn tracks() -> Vec<Track> {
        let t = |id, genre: &str, year, played: i64, liked| Track {
            id,
            title: format!("T{id}"),
            artist: "Banda".into(),
            genre: genre.into(),
            year,
            last_played_at: played * DAY,
            added_at: id * DAY,
            duration_ms: 180_000,
            liked,
            ..Default::default()
        };
        vec![t(1, "Rock", 1994, 850, true), t(2, "Pop Rock", 1998, 990, false), t(3, "Rock", 2005, 0, false), t(4, "", 0, 0, true)]
    }

    fn ids(all: bool, rules: &[(Field, Op, &str)]) -> Vec<i64> {
        let rules = rules.iter().map(|(field, op, v)| Rule { field: *field, op: *op, value: v.to_string() }).collect();
        let t = tracks();
        RuleSet { all, rules, order: Order::Oldest, limit: 0 }.ids(&t, &Index::build(&t, &Default::default()), NOW)
    }

    #[test]
    fn nineties_rock_not_heard_in_three_months() {
        let got = ids(true, &[
            (Field::Genre, Op::Contains, "rock"),
            (Field::Year, Op::AtLeast, "1990"),
            (Field::Year, Op::AtMost, "1999"),
            (Field::Played, Op::Before, "90"),
        ]);
        assert_eq!(got, [1]);
    }

    #[test]
    fn each_kind_of_rule() {
        assert_eq!(ids(true, &[(Field::Year, Op::AtMost, "2000")]), [1, 2], "ano desconhecido fica de fora");
        assert_eq!(ids(true, &[(Field::Genre, Op::Lacks, "rock")]), [4]);
        assert_eq!(ids(true, &[(Field::Played, Op::Within, "30")]), [2]);
        assert_eq!(ids(true, &[(Field::Played, Op::Before, "30")]), [3, 4, 1], "nunca ouvida também conta");
        assert_eq!(ids(true, &[(Field::Liked, Op::No, "")]), [3, 2]);
        assert_eq!(ids(false, &[(Field::Liked, Op::Yes, ""), (Field::Year, Op::AtLeast, "2005")]), [3, 4, 1]);
        assert_eq!(ids(true, &[(Field::Minutes, Op::AtMost, "3,5"), (Field::Artist, Op::Contains, "bánda")]).len(), 4);
        assert!(ids(true, &[(Field::Genre, Op::Contains, " ")]).is_empty(), "regra vazia não é a biblioteca toda");
    }

    #[test]
    fn saved_and_read_back() {
        let lib = Library::in_memory();
        let mut p = RulePlaylist { id: 0, name: "Minha".into(), set: RuleSet { limit: 25, ..Default::default() } };
        p.id = lib.save_rule_playlist(&p);
        assert_eq!(lib.rule_playlists(), [p.clone()]);
        p.name = "Outra".into();
        lib.save_rule_playlist(&p);
        lib.conn.execute("INSERT INTO rule_playlists (name, rules) VALUES ('Futura', '{\"x\":1}')", []).unwrap();
        assert_eq!(lib.rule_playlists(), [p.clone()], "o que não se entende não derruba o resto");
        lib.delete_rule_playlist(p.id);
        assert!(lib.rule_playlists().is_empty());
    }
}
