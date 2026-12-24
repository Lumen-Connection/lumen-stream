//! Combinar músicas pelo som: ordem por BPM e tom, transição sem silêncio, rádio por
//! humor, caminho entre duas músicas. Lógica pura.

use std::collections::{HashMap, HashSet};

use super::facts::Facts;
use super::library::Track;
use super::radio::noise;

pub type FactsMap = HashMap<i64, Facts>;

/// Cortes menores que isto não se percebem, e não valem mexer no fim da música.
const WORTH_CUTTING_MS: i64 = 700;
/// Um silêncio enorme no começo pode ser de propósito.
const MAX_LEAD_MS: i64 = 20_000;

/// Hora e lado da roda dos tons (`8A` → 8, A).
fn wheel(key: &str) -> Option<(i32, bool)> {
    let minor = key.ends_with('A');
    let n: i32 = key.strip_suffix(['A', 'B'])?.parse().ok()?;
    (1..=12).contains(&n).then_some((n, minor))
}

pub fn valid_key(key: &str) -> bool {
    wheel(key).is_some()
}

/// Quão longe dois tons estão: 0 é o mesmo, 1 combina, 6 é o mais distante.
pub fn key_distance(a: &str, b: &str) -> Option<i32> {
    let ((a, x), (b, y)) = (wheel(a)?, wheel(b)?);
    let d = (a - b).rem_euclid(12);
    Some(d.min(12 - d) + i32::from(x != y))
}

/// `8A` → "Lá menor".
pub fn key_name(key: &str, pt: bool) -> String {
    const MINOR: [usize; 12] = [8, 3, 10, 5, 0, 7, 2, 9, 4, 11, 6, 1];
    const MAJOR: [usize; 12] = [11, 6, 1, 8, 3, 10, 5, 0, 7, 2, 9, 4];
    const PT: [&str; 12] = ["Dó", "Dó♯", "Ré", "Mi♭", "Mi", "Fá", "Fá♯", "Sol", "Lá♭", "Lá", "Si♭", "Si"];
    const EN: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
    let Some((n, minor)) = wheel(key) else { return String::new() };
    let note = if minor { MINOR } else { MAJOR }[n as usize - 1];
    match (pt, minor) {
        (true, true) => format!("{} menor", PT[note]),
        (true, false) => format!("{} maior", PT[note]),
        (false, true) => format!("{} minor", EN[note]),
        (false, false) => format!("{} major", EN[note]),
    }
}

/// O BPM da etiqueta vale mais: a pessoa pode tê-lo corrigido.
pub fn bpm_of(t: &Track, f: Option<&Facts>) -> f32 {
    if t.bpm > 0 { t.bpm as f32 } else { f.map_or(0.0, |f| f.sound.bpm) }
}

/// Diferença de ritmo, em fração. Metade e dobro contam como parecidos.
fn tempo_gap(a: f32, b: f32) -> Option<f32> {
    if a <= 0.0 || b <= 0.0 {
        return None;
    }
    let r = (a / b).max(b / a);
    Some((r - 1.0).min((r / 2.0 - 1.0).abs() + 0.05))
}

/// Quanto uma passagem de `a` para `b` incomoda. O que não se sabe pesa um meio-termo.
pub fn cost(a: &Track, b: &Track, facts: &FactsMap) -> f32 {
    let (x, y) = (facts.get(&a.id), facts.get(&b.id));
    let tempo = tempo_gap(bpm_of(a, x), bpm_of(b, y)).map_or(1.2, |g| (g * 10.0).min(4.0));
    let (Some(x), Some(y)) = (x.filter(|f| f.measured), y.filter(|f| f.measured)) else { return tempo + 2.0 };
    let key = key_distance(&x.sound.key, &y.sound.key).map_or(1.0, |d| (d - 1).max(0) as f32 * 0.4);
    let energy = (x.sound.energy - y.sound.energy).abs() as f32 / 25.0;
    tempo + key + energy
}

/// Põe a lista em ordem de ritmo e tom: começa na mais lenta e vai sempre para a que
/// melhor combina, com um empurrão para o ritmo subir. As sem medida vão ao final.
pub fn order(ids: &[i64], track: impl Fn(i64) -> Option<Track>, facts: &FactsMap) -> Vec<i64> {
    let all: Vec<Track> = ids.iter().filter_map(|i| track(*i)).collect();
    let bpm = |t: &Track| bpm_of(t, facts.get(&t.id));
    let (mut left, blind): (Vec<Track>, Vec<Track>) = all.into_iter().partition(|t| bpm(t) > 0.0);
    let mut out = Vec::with_capacity(ids.len());
    let Some(first) = (0..left.len()).min_by(|a, b| bpm(&left[*a]).total_cmp(&bpm(&left[*b])).then(a.cmp(b))) else {
        return ids.to_vec();
    };
    let mut now = left.remove(first);
    loop {
        out.push(now.id);
        let back = |t: &Track| ((bpm(&now) - bpm(t)) / 8.0).max(0.0);
        let next = (0..left.len()).min_by(|a, b| {
            let c = |i: usize| cost(&now, &left[i], facts) + back(&left[i]);
            c(*a).total_cmp(&c(*b)).then(a.cmp(b))
        });
        let Some(i) = next else { break };
        now = left.remove(i);
    }
    out.extend(blind.iter().map(|t| t.id));
    out
}

/// Um caminho de `from` até `to` que muda aos poucos: cada passo busca o ponto do
/// meio do que falta, em ritmo, energia e tom.
pub fn path(from: i64, to: i64, steps: usize, tracks: &[Track], facts: &FactsMap) -> Option<Vec<i64>> {
    let by_id: HashMap<i64, &Track> = tracks.iter().map(|t| (t.id, t)).collect();
    let (a, b) = (*by_id.get(&from)?, *by_id.get(&to)?);
    let known = |t: &Track| facts.get(&t.id).filter(|f| f.measured && bpm_of(t, Some(f)) > 0.0);
    let (fa, fb) = (known(a)?, known(b)?);
    if from == to {
        return None;
    }
    let mut used = HashSet::from([from, to]);
    let mut out = vec![from];
    let mut last = a;
    for i in 1..=steps {
        let k = i as f32 / (steps + 1) as f32;
        let mid = |x: f32, y: f32| x + (y - x) * k;
        let bpm = mid(bpm_of(a, Some(fa)), bpm_of(b, Some(fb)));
        let energy = mid(fa.sound.energy as f32, fb.sound.energy as f32);
        let best = tracks
            .iter()
            .filter(|t| !t.missing && !used.contains(&t.id))
            .filter_map(|t| Some((t, known(t)?)))
            .map(|(t, f)| {
                let off = tempo_gap(bpm_of(t, Some(f)), bpm).unwrap_or(1.0) * 14.0
                    + (f.sound.energy as f32 - energy).abs() / 14.0;
                // Perto do fim, o tom da chegada passa a importar.
                let end = key_distance(&f.sound.key, &fb.sound.key).unwrap_or(3) as f32 * 0.35 * k;
                let same = if !t.artist.is_empty() && t.artist == last.artist { 1.2 } else { 0.0 };
                (off + cost(last, t, facts) * 0.6 + end + same, t)
            })
            .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.id.cmp(&y.1.id)));
        let Some((_, t)) = best else { break };
        used.insert(t.id);
        out.push(t.id);
        last = t;
    }
    out.push(to);
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Focus,
    Happy,
    Workout,
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::Calm, Mood::Focus, Mood::Happy, Mood::Workout];

    /// Onde os controles começam: energia e ritmo.
    pub fn preset(self) -> (i64, i64) {
        match self {
            Mood::Calm => (25, 80),
            Mood::Focus => (45, 100),
            Mood::Happy => (70, 118),
            Mood::Workout => (85, 140),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodSet {
    pub mood: Mood,
    /// 0 a 100.
    pub energy: i64,
    pub bpm: i64,
    /// 0 = só as que você mais ouve, 100 = só as que quase não ouviu.
    pub discover: i64,
}

impl MoodSet {
    pub fn of(mood: Mood) -> Self {
        let (energy, bpm) = mood.preset();
        MoodSet { mood, energy, bpm, discover: 35 }
    }
}

const RADIO: usize = 50;

/// Uma fila com o clima pedido. Só entra quem já foi medido.
pub fn mood(set: MoodSet, tracks: &[Track], facts: &FactsMap, dice: i64) -> Vec<i64> {
    let known: Vec<(&Track, &Facts)> =
        tracks.iter().filter(|t| !t.missing).filter_map(|t| Some((t, facts.get(&t.id).filter(|f| f.measured)?))).collect();
    // A energia vale pelo lugar dentro da biblioteca: quem só tem música calma também
    // tem as mais agitadas dela.
    let mut levels: Vec<i64> = known.iter().map(|(_, f)| f.sound.energy).collect();
    levels.sort_unstable();
    let rank = |e: i64| levels.partition_point(|x| *x < e) as f32 / levels.len().max(1) as f32 * 100.0;
    let most = known.iter().map(|(t, _)| t.play_count).max().unwrap_or(0).max(1) as f32;
    let mut pool: Vec<(f32, &Track)> = known
        .iter()
        .map(|(t, f)| {
            let energy = (rank(f.sound.energy) * 0.6 + f.sound.energy as f32 * 0.4 - set.energy as f32).abs() / 100.0;
            let tempo = tempo_gap(bpm_of(t, Some(f)), set.bpm as f32).unwrap_or(0.5).min(1.0);
            let heard = (1.0 + t.play_count as f32).ln() / (1.0 + most).ln();
            let known = (1.0 - heard - set.discover as f32 / 100.0).abs();
            // Tom menor puxa para o calmo; maior, para o alegre.
            let minor = f.sound.key.ends_with('A');
            let color = match set.mood {
                Mood::Calm if !minor => 0.05,
                Mood::Happy if minor => 0.12,
                _ => 0.0,
            };
            let luck = (noise(t.id, dice) % 1000) as f32 / 1000.0 * 0.22;
            (energy * 1.6 + tempo + known * 0.5 + color + luck, *t)
        })
        .collect();
    pool.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    pool.truncate(RADIO);
    spread(pool.into_iter().map(|x| x.1).collect())
}

/// Afasta músicas do mesmo artista, mexendo o mínimo na ordem.
pub(super) fn spread(mut list: Vec<&Track>) -> Vec<i64> {
    let mut out: Vec<&Track> = Vec::with_capacity(list.len());
    while !list.is_empty() {
        let near: Vec<&str> = out.iter().rev().take(2).map(|t| t.artist.as_str()).filter(|a| !a.is_empty()).collect();
        let at = list.iter().position(|t| !near.contains(&t.artist.as_str())).unwrap_or(0);
        out.push(list.remove(at));
    }
    out.iter().map(|t| t.id).collect()
}

/// Como passar de uma música para a outra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transition {
    /// Onde a que sai termina; 0 = no fim do arquivo.
    pub cut_ms: u64,
    /// Onde a que entra começa.
    pub from_ms: u64,
    pub fade_ms: u64,
}

/// Tira o silêncio dos dois lados e escolhe quanto misturar: mais quando ritmo e tom
/// combinam, nada em faixas vizinhas do mesmo disco. `fixed` é o crossfade da pessoa,
/// que vale quando maior que zero.
pub fn transition(a: &Track, b: &Track, facts: &FactsMap, fixed_ms: u64) -> Transition {
    let same_album = !a.album.is_empty() && a.album == b.album && a.disc_no == b.disc_no && a.track_no > 0;
    if same_album && b.track_no == a.track_no + 1 {
        return Transition { fade_ms: 0, ..Default::default() };
    }
    let known = |t: &Track| facts.get(&t.id).filter(|f| f.measured);
    let (fa, fb) = (known(a), known(b));
    let cut_ms = fa
        .map(|f| f.sound.end_ms)
        .filter(|end| *end > 30_000 && a.duration_ms - end > WORTH_CUTTING_MS)
        .unwrap_or(0) as u64;
    let from_ms = fb.map(|f| f.sound.start_ms).filter(|s| (WORTH_CUTTING_MS..MAX_LEAD_MS).contains(s)).unwrap_or(0) as u64;
    let fade_ms = match (fixed_ms, fa, fb) {
        (0, Some(x), Some(y)) => {
            let near = tempo_gap(bpm_of(a, Some(x)), bpm_of(b, Some(y))).is_some_and(|g| g < 0.07);
            let tuned = key_distance(&x.sound.key, &y.sound.key).is_some_and(|d| d <= 1);
            match (near, tuned) {
                (true, true) => 6000,
                (true, false) | (false, true) => 3500,
                _ => 1500,
            }
        }
        (n, ..) => n,
    };
    Transition { cut_ms, from_ms, fade_ms }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::analysis::Sound;

    fn song(id: i64, bpm: f32, key: &str, energy: i64) -> (Track, Facts) {
        let t = Track { id, title: format!("t{id}"), artist: format!("a{}", id % 3), duration_ms: 200_000, ..Default::default() };
        let sound = Sound { bpm, key: key.into(), energy, start_ms: 40, end_ms: 199_900, ..Default::default() };
        (t, Facts { sound, measured: true, ..Default::default() })
    }

    fn library(songs: Vec<(Track, Facts)>) -> (Vec<Track>, FactsMap) {
        let facts = songs.iter().map(|(t, f)| (t.id, f.clone())).collect();
        (songs.into_iter().map(|x| x.0).collect(), facts)
    }

    #[test]
    fn keys_are_named_and_compared_around_the_wheel() {
        assert_eq!((key_name("8A", true), key_name("8B", false)), ("Lá menor".into(), "C major".into()));
        assert_eq!((key_name("11B", true), key_name("5A", false)), ("Lá maior".into(), "C minor".into()));
        assert_eq!((key_distance("12A", "1A"), key_distance("8A", "8B"), key_distance("8A", "2A")), (Some(1), Some(1), Some(6)));
        assert_eq!(key_distance("", "2A"), None);
        assert!(!valid_key("13A") && !valid_key("A") && valid_key("1B"));
    }

    #[test]
    fn ordering_climbs_and_keeps_unmeasured_last() {
        let (tracks, mut facts) =
            library(vec![song(1, 128.0, "8A", 60), song(2, 90.0, "8A", 30), song(3, 0.0, "", 0), song(4, 126.0, "8A", 58), song(5, 95.0, "9A", 35)]);
        facts.remove(&3);
        let get = |id: i64| tracks.iter().find(|t| t.id == id).cloned();
        assert_eq!(order(&[1, 2, 3, 4, 5], get, &facts), [2, 5, 4, 1, 3]);
        assert_eq!(order(&[3], get, &facts), [3], "sem medida nenhuma, fica como está");
    }

    #[test]
    fn a_path_changes_little_by_little() {
        let (tracks, facts) = library((0..11).map(|i| song(i, 80.0 + 6.0 * i as f32, "8A", 20 + 6 * i)).collect());
        let p = path(0, 10, 4, &tracks, &facts).unwrap();
        assert_eq!((p[0], p[p.len() - 1], p.len()), (0, 10, 6));
        assert!(p.windows(2).all(|w| w[0] < w[1]), "{p:?}");
        assert_eq!(path(0, 0, 4, &tracks, &facts), None);
        assert_eq!(path(0, 99, 4, &tracks, &facts), None);
    }

    #[test]
    fn a_calm_radio_and_a_workout_one_pick_different_songs() {
        let (tracks, facts) = library((0..60).map(|i| song(i, 70.0 + 1.6 * i as f32, "8A", i * 100 / 60)).collect());
        let mean = |m| {
            let ids = mood(MoodSet::of(m), &tracks, &facts, 7);
            let top: Vec<i64> = ids.into_iter().take(15).collect();
            top.iter().map(|i| facts[i].sound.energy).sum::<i64>() / 15
        };
        assert!(mean(Mood::Calm) + 25 < mean(Mood::Workout), "{} {}", mean(Mood::Calm), mean(Mood::Workout));
        assert!(mood(MoodSet::of(Mood::Calm), &tracks, &HashMap::new(), 7).is_empty());
    }

    #[test]
    fn transitions_cut_silence_and_leave_albums_alone() {
        let ((mut a, mut fa), (mut b, mut fb)) = (song(1, 120.0, "8A", 50), song(2, 121.0, "8A", 50));
        fa.sound.end_ms = 190_000;
        fb.sound.start_ms = 3_000;
        let facts: FactsMap = [(1, fa), (2, fb)].into();
        assert_eq!(transition(&a, &b, &facts, 0), Transition { cut_ms: 190_000, from_ms: 3_000, fade_ms: 6_000 });
        assert_eq!(transition(&a, &b, &facts, 2_000).fade_ms, 2_000);
        assert_eq!(transition(&a, &b, &HashMap::new(), 0), Transition::default());
        (a.album, b.album) = ("X".into(), "X".into());
        (a.track_no, b.track_no) = (1, 2);
        assert_eq!(transition(&a, &b, &facts, 4_000), Transition::default());
    }
}
