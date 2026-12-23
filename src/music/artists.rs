//! Quem canta cada música. Os arquivos trazem um texto só ("Tame Impala, JENNIE");
//! aqui ele vira uma lista de artistas.
//!
//! O texto do arquivo nunca muda: a separação é calculada na hora e serve só para
//! montar os perfis. Ordem de decisão: correção da pessoa, nomes protegidos,
//! "feat."/";", vírgula e, por último, "&"/"x"/"/", que só separam quando os dois
//! lados já existem sozinhos na biblioteca.

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use super::import::fold;
use super::library::{Library, Track, bump};

/// Nomes com vírgula ou "&" que são um artista só. Curta de propósito: o que
/// faltar se corrige em dois cliques.
const PROTECTED: [&str; 14] = [
    "Tyler, The Creator",
    "Earth, Wind & Fire",
    "Crosby, Stills & Nash",
    "Crosby, Stills, Nash & Young",
    "Emerson, Lake & Palmer",
    "Blood, Sweat & Tears",
    "Peter, Paul and Mary",
    "Peter, Paul & Mary",
    "Dave Dee, Dozy, Beaky, Mick & Tich",
    "Simon & Garfunkel",
    "Hall & Oates",
    "Daryl Hall & John Oates",
    "Chitãozinho & Xororó",
    "AC/DC",
];

const FEAT: [&str; 6] = ["feat.", "feat", "ft.", "ft", "featuring", "part."];
const WEAK: [&str; 4] = [" & ", " x ", " X ", "/"];

/// Chave de comparação. Nomes só de símbolos ("!!!") ficam como são.
pub fn key(name: &str) -> String {
    let k = fold(name);
    if k.is_empty() { name.trim().to_lowercase() } else { k }
}

/// As correções da pessoa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// Texto inteiro do arquivo → artistas. Um só = "é um artista só".
    pub whole: HashMap<String, Vec<String>>,
    /// Nome → o nome com que ele se junta.
    pub alias: HashMap<String, String>,
    /// Gravadoras e canais: não são artistas.
    pub hidden: HashMap<String, String>,
}

impl Rules {
    fn protects(&self, k: &str) -> bool {
        PROTECTED.iter().any(|p| key(p) == k) || self.whole.get(k).is_some_and(|v| v.len() == 1)
    }

    fn resolve(&self, name: &str) -> String {
        let mut name = name.to_string();
        // O limite evita rodar para sempre se duas correções apontarem uma para a outra.
        for _ in 0..8 {
            match self.alias.get(&key(&name)) {
                Some(to) if key(to) != key(&name) => name = to.clone(),
                Some(to) => return to.clone(),
                None => break,
            }
        }
        name
    }
}

/// Os artistas de um texto. `alone` são os nomes que existem sozinhos na biblioteca.
pub fn split(raw: &str, rules: &Rules, alone: &HashSet<String>) -> Vec<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let parts = match rules.whole.get(&key(raw)) {
        Some(list) => list.clone(),
        None if rules.protects(&key(raw)) => vec![raw.to_string()],
        None => strong(raw)
            .iter()
            .flat_map(|p| commas(p, rules, alone))
            .flat_map(|p| weak(&p, rules, alone))
            .collect(),
    };
    let mut seen = HashSet::new();
    parts
        .iter()
        .map(|p| rules.resolve(p.trim()))
        .filter(|p| !p.is_empty() && !rules.hidden.contains_key(&key(p)))
        .filter(|p| seen.insert(key(p)))
        .collect()
}

/// Corta em ";" e em "feat." e parecidos, com ou sem parênteses.
fn strong(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for piece in s.split(';') {
        for word in piece.split_whitespace() {
            let bare = word.trim_start_matches(['(', '[']).to_lowercase();
            let last = out.last_mut().expect("começa com um");
            // Só no meio: uma banda pode se chamar "Feat".
            if FEAT.contains(&bare.as_str()) && !last.is_empty() {
                out.push(String::new());
                continue;
            }
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(word);
        }
        out.push(String::new());
    }
    let count = |s: &str, c| s.matches(c).count();
    out.into_iter()
        .map(|p| {
            // Fecha-parêntese que sobrou do "(feat. Fulano)".
            let open = count(&p, '(') + count(&p, '[');
            let close = count(&p, ')') + count(&p, ']');
            if close > open { p.trim_end_matches([')', ']']).to_string() } else { p }
        })
        .filter(|p| !p.trim().is_empty())
        .collect()
}

fn commas(s: &str, rules: &Rules, alone: &HashSet<String>) -> Vec<String> {
    let pieces: Vec<&str> = s.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < pieces.len() {
        // O nome protegido mais comprido que começa aqui.
        if let Some(j) = (i + 1..pieces.len()).rev().find(|j| rules.protects(&key(&pieces[i..=*j].join(", ")))) {
            out.push(pieces[i..=j].join(", "));
            i = j + 1;
            continue;
        }
        let k = key(pieces[i]);
        let tail = (k.starts_with("the ") && !alone.contains(&k)) || k == "jr" || k == "sr";
        match out.last_mut() {
            Some(last) if tail => {
                last.push_str(", ");
                last.push_str(pieces[i]);
            }
            _ => out.push(pieces[i].to_string()),
        }
        i += 1;
    }
    out
}

fn weak(s: &str, rules: &Rules, alone: &HashSet<String>) -> Vec<String> {
    if rules.protects(&key(s)) {
        return vec![s.to_string()];
    }
    let mut parts = vec![s];
    for sep in WEAK {
        parts = parts.into_iter().flat_map(|p| p.split(sep)).collect();
    }
    let known = |p: &&str| alone.contains(&key(p)) || rules.alias.contains_key(&key(p));
    if parts.len() > 1 && parts.iter().all(known) {
        parts.into_iter().map(|p| p.trim().to_string()).collect()
    } else {
        vec![s.to_string()]
    }
}

/// Quem o título diz que participa: "Dracula ft. JENNIE". Só vale para quem já
/// aparece sozinho na biblioteca, porque título tem de tudo.
fn from_title(title: &str, rules: &Rules, alone: &HashSet<String>) -> Vec<String> {
    let parts = strong(title);
    let mut out = Vec::new();
    for p in parts.iter().skip(1) {
        // Depois de um parêntese já não é nome: "feat. Fulano) [Clipe]".
        let name = p.split([')', ']', '(', '[']).next().unwrap_or_default();
        out.extend(split(name, rules, alone));
    }
    out.retain(|n| alone.contains(&key(n)));
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Artist {
    pub key: String,
    /// A grafia mais comum na biblioteca.
    pub name: String,
    /// Músicas em que vem primeiro.
    pub tracks: Vec<i64>,
    /// Músicas em que participa.
    pub featured: Vec<i64>,
}

impl Artist {
    pub fn count(&self) -> usize {
        self.tracks.len() + self.featured.len()
    }

    pub fn all(&self) -> Vec<i64> {
        self.tracks.iter().chain(&self.featured).copied().collect()
    }
}

/// Todos os artistas da biblioteca, em ordem alfabética.
#[derive(Clone, Debug, Default)]
pub struct Index {
    pub list: Vec<Artist>,
    by_key: HashMap<String, usize>,
    by_track: HashMap<i64, Vec<String>>,
}

impl Index {
    pub fn build(tracks: &[Track], rules: &Rules) -> Self {
        let alone: HashSet<String> =
            tracks.iter().filter(|t| !t.artist.is_empty()).map(|t| key(&t.artist)).collect();
        // Muitas músicas dividem o mesmo texto: cada um é separado uma vez só.
        let mut cache: HashMap<&str, Vec<String>> = HashMap::new();
        let mut spellings: HashMap<String, HashMap<String, usize>> = HashMap::new();
        let mut found: HashMap<String, Artist> = HashMap::new();
        let mut by_track = HashMap::new();
        for t in tracks {
            let mut names = cache.entry(&t.artist).or_insert_with(|| split(&t.artist, rules, &alone)).clone();
            for n in from_title(&t.title, rules, &alone) {
                if !names.iter().any(|x| key(x) == key(&n)) {
                    names.push(n);
                }
            }
            for (i, n) in names.iter().enumerate() {
                let k = key(n);
                *spellings.entry(k.clone()).or_default().entry(n.clone()).or_default() += 1;
                let a = found.entry(k.clone()).or_insert_with(|| Artist { key: k, ..Default::default() });
                if i == 0 { a.tracks.push(t.id) } else { a.featured.push(t.id) }
            }
            by_track.insert(t.id, names);
        }
        let mut list: Vec<Artist> = found.into_values().collect();
        for a in &mut list {
            let names = spellings.remove(&a.key).unwrap_or_default();
            a.name = names.into_iter().max_by(|a, b| (a.1, &b.0).cmp(&(b.1, &a.0))).map(|x| x.0).unwrap_or_default();
        }
        list.sort_by(|a, b| a.key.cmp(&b.key));
        let by_key = list.iter().enumerate().map(|(i, a)| (a.key.clone(), i)).collect();
        Index { list, by_key, by_track }
    }

    pub fn get(&self, name: &str) -> Option<&Artist> {
        self.by_key.get(&key(name)).map(|i| &self.list[*i])
    }

    /// Os artistas de uma música, o principal primeiro.
    pub fn of(&self, track: i64) -> &[String] {
        self.by_track.get(&track).map_or(&[], |v| v)
    }
}

impl Library {
    pub fn artist_rules(&self) -> Rules {
        let mut r = Rules::default();
        let Ok(mut stmt) = self.conn.prepare("SELECT name_key, kind, value FROM artist_rules") else { return r };
        let rows = stmt.query_map([], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, String>(2)?)));
        for (k, kind, value) in rows.into_iter().flatten().flatten() {
            match kind.as_str() {
                "whole" => drop(r.whole.insert(k, serde_json::from_str(&value).unwrap_or_default())),
                "alias" => drop(r.alias.insert(k, value)),
                "hidden" => drop(r.hidden.insert(k, value)),
                _ => {}
            }
        }
        r
    }

    fn set_rule(&self, name: &str, kind: &str, value: &str) {
        let done = self.conn.execute(
            "INSERT OR REPLACE INTO artist_rules (name_key, kind, value) VALUES (?1, ?2, ?3)",
            params![key(name), kind, value],
        );
        if let Err(e) = done {
            crate::applog::error(&format!("correção de artista: {e}"));
        }
        bump();
    }

    /// "É um artista só" (um nome) ou a separação escolhida (vários).
    pub fn set_artist_split(&self, raw: &str, names: &[String]) {
        self.set_rule(raw, "whole", &serde_json::to_string(names).unwrap_or_default());
    }

    pub fn merge_artist(&self, from: &str, into: &str) {
        self.set_rule(from, "alias", into);
    }

    pub fn hide_artist(&self, name: &str) {
        self.set_rule(name, "hidden", name);
    }

    /// O valor guardado de uma correção, para desfazer a troca dela.
    pub fn artist_rule(&self, name: &str, kind: &str) -> Option<String> {
        let sql = "SELECT value FROM artist_rules WHERE name_key = ?1 AND kind = ?2";
        self.conn.query_row(sql, [&key(name), kind], |r| r.get(0)).ok()
    }

    /// Volta uma correção ao que era antes (`None` = não havia).
    pub fn restore_artist_rule(&self, name: &str, kind: &str, before: Option<&str>) {
        match before {
            Some(v) => self.set_rule(name, kind, v),
            None => self.drop_artist_rule(&key(name), kind),
        }
    }

    /// Desfaz uma correção. `rule_key` é a chave de `Rules`.
    pub fn drop_artist_rule(&self, rule_key: &str, kind: &str) {
        self.conn.execute("DELETE FROM artist_rules WHERE name_key = ?1 AND kind = ?2", [rule_key, kind]).ok();
        bump();
    }

    pub fn artist_images(&self) -> HashMap<String, String> {
        self.conn
            .prepare("SELECT name_key, image FROM artist_images")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    pub fn set_artist_image(&self, name: &str, image: &str) {
        let done = if image.is_empty() {
            self.conn.execute("DELETE FROM artist_images WHERE name_key = ?1", [key(name)])
        } else {
            self.conn.execute("INSERT OR REPLACE INTO artist_images (name_key, image) VALUES (?1, ?2)", [&key(name), image])
        };
        if let Err(e) = done {
            crate::applog::error(&format!("foto de artista: {e}"));
        }
        bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| key(n)).collect()
    }

    fn cut(raw: &str, alone: &[&str]) -> Vec<String> {
        split(raw, &Rules::default(), &known(alone))
    }

    #[test]
    fn commas_split_but_protected_names_stay_whole() {
        assert_eq!(cut("Tame Impala, JENNIE", &[]), ["Tame Impala", "JENNIE"]);
        assert_eq!(cut("Tyler, The Creator", &[]), ["Tyler, The Creator"]);
        assert_eq!(cut("Kali Uchis, Tyler, The Creator", &[]), ["Kali Uchis", "Tyler, The Creator"]);
        assert_eq!(cut("Kali Uchis, Earth, Wind & Fire, JENNIE", &[]), ["Kali Uchis", "Earth, Wind & Fire", "JENNIE"]);
        assert_eq!(cut("JENNIE, The Weeknd", &["The Weeknd"]), ["JENNIE", "The Weeknd"]);
        assert_eq!(cut("Florence, The Machine", &[]), ["Florence, The Machine"], "“The” desconhecido não é outro artista");
        assert_eq!(cut("Sammy Davis, Jr.", &[]), ["Sammy Davis, Jr."]);
        assert_eq!(cut("Lotus Juice, ATLUS, Lotus Juice", &[]), ["Lotus Juice", "ATLUS"], "repetido conta uma vez");
    }

    #[test]
    fn weak_marks_need_both_sides_known() {
        assert_eq!(cut("Simon & Garfunkel", &["Simon", "Garfunkel"]), ["Simon & Garfunkel"]);
        assert_eq!(cut("Bob Marley & The Wailers", &["Bob Marley"]), ["Bob Marley & The Wailers"]);
        assert_eq!(cut("JENNIE & Dua Lipa", &["JENNIE", "Dua Lipa"]), ["JENNIE", "Dua Lipa"]);
        assert_eq!(cut("AC/DC", &["AC", "DC"]), ["AC/DC"]);
        assert_eq!(cut("Axwell", &["A", "well"]), ["Axwell"]);
    }

    #[test]
    fn feat_and_semicolon_always_split() {
        assert_eq!(cut("Drake feat. Rihanna", &[]), ["Drake", "Rihanna"]);
        assert_eq!(cut("Drake (ft. Rihanna)", &[]), ["Drake", "Rihanna"]);
        assert_eq!(cut("A;B; C", &[]), ["A", "B", "C"]);
        assert_eq!(cut("Feat", &[]), ["Feat"]);
        assert_eq!(cut("Swift", &[]), ["Swift"], "“ft” dentro da palavra não conta");
        assert_eq!(cut("Banda (Ao Vivo)", &[]), ["Banda (Ao Vivo)"]);
        assert!(cut("  ", &[]).is_empty());
    }

    #[test]
    fn the_person_has_the_last_word() {
        let mut r = Rules::default();
        r.whole.insert(key("Fulano, Beltrano"), vec!["Fulano, Beltrano".into()]);
        r.whole.insert(key("Um e Dois"), vec!["Um".into(), "Dois".into()]);
        r.alias.insert(key("Jennie Kim"), "JENNIE".into());
        r.hidden.insert(key("Atlantic Records"), "Atlantic Records".into());
        let cut = |s: &str| split(s, &r, &HashSet::new());
        assert_eq!(cut("Fulano, Beltrano"), ["Fulano, Beltrano"]);
        assert_eq!(cut("Ciclano, Fulano, Beltrano"), ["Ciclano", "Fulano, Beltrano"], "protege também na parceria");
        assert_eq!(cut("Um e Dois"), ["Um", "Dois"]);
        assert_eq!(cut("Atlantic Records, Jennie Kim"), ["JENNIE"]);
        assert!(cut("Atlantic Records").is_empty());
        // Duas correções em círculo não travam.
        r.alias.insert(key("a"), "b".into());
        r.alias.insert(key("b"), "a".into());
        assert_eq!(split("a", &r, &HashSet::new()).len(), 1);
    }

    fn track(id: i64, title: &str, artist: &str) -> Track {
        Track { id, title: title.into(), artist: artist.into(), ..Default::default() }
    }

    #[test]
    fn the_index_gathers_songs_and_guest_spots() {
        let tracks = [
            track(1, "ZEN", "JENNIE"),
            track(2, "Like", "JENNIE"),
            track(3, "Power Trip", "Atlantic Records, Jennie"),
            track(4, "Dracula (Remix) ft. JENNIE [Clipe]", "Tame Impala"),
            track(5, "Solta", ""),
            track(6, "Outra ft. Ninguém", "Tame Impala"),
        ];
        let i = Index::build(&tracks, &Rules::default());
        let j = i.get("jennie").unwrap();
        assert_eq!((j.name.as_str(), &j.tracks[..], &j.featured[..]), ("JENNIE", &[1, 2][..], &[3, 4][..]));
        assert_eq!(i.of(4), ["Tame Impala", "JENNIE"]);
        assert!(i.of(5).is_empty() && i.get("Ninguém").is_none());
        let mut r = Rules::default();
        r.hidden.insert(key("Atlantic Records"), String::new());
        assert_eq!(Index::build(&tracks, &r).get("JENNIE").unwrap().tracks, [1, 2, 3], "sem a gravadora, é a principal");
    }

    #[test]
    fn corrections_survive_in_the_library() {
        let lib = Library::in_memory();
        lib.set_artist_split("A, B", &["A, B".into()]);
        lib.merge_artist("Jennie Kim", "JENNIE");
        lib.hide_artist("Selo");
        let r = lib.artist_rules();
        assert_eq!(r.whole[&key("A, B")], ["A, B"]);
        assert_eq!((r.alias.len(), r.hidden.len()), (1, 1));
        lib.drop_artist_rule(&key("Selo"), "hidden");
        assert!(lib.artist_rules().hidden.is_empty());
        lib.set_artist_image("JENNIE", "C:/foto.png");
        assert_eq!(lib.artist_images()[&key("jennie")], "C:/foto.png");
        lib.set_artist_image("JENNIE", "");
        assert!(lib.artist_images().is_empty());
    }
}
