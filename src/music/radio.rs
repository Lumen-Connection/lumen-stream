//! Rádio da música: uma fila parecida com ela, só com o que está na biblioteca.
//! Nada é buscado na internet.

use std::collections::{HashMap, HashSet};

use super::artists::{self, Index};
use super::import::fold;
use super::library::Track;

const SIZE: usize = 50;

/// Número embaralhado, sempre o mesmo para os mesmos dois.
pub fn noise(id: i64, seed: i64) -> u64 {
    let mut x = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 29)
}

fn genres(t: &Track) -> HashSet<String> {
    t.genre.split([',', ';', '/', '|']).map(fold).filter(|g| !g.is_empty()).collect()
}

/// A própria música e depois as parecidas. Estar na mesma playlist conta: foi a
/// pessoa quem juntou, e muito arquivo baixado não traz gênero nem ano.
pub fn build(seed: &Track, tracks: &[Track], artists: &Index, playlists: &HashMap<i64, Vec<i64>>, dice: i64) -> Vec<i64> {
    let who: HashSet<String> = artists.of(seed.id).iter().map(|a| artists::key(a)).collect();
    let mood = genres(seed);
    let mut together: HashMap<i64, usize> = HashMap::new();
    // Uma playlist com a biblioteca inteira não diz nada sobre ninguém.
    for ids in playlists.values().filter(|v| v.contains(&seed.id) && v.len() * 2 < tracks.len().max(40)) {
        for id in ids {
            *together.entry(*id).or_default() += 1;
        }
    }
    let mut pool: Vec<(f64, &Track)> = tracks
        .iter()
        .filter(|t| t.id != seed.id && !t.missing)
        .filter_map(|t| {
            let same = artists.of(t.id).iter().any(|a| who.contains(&artists::key(a)));
            let genre = genres(t).intersection(&mood).count() > 0;
            let shared = together.get(&t.id).copied().unwrap_or(0).min(3) as f64;
            let mut like = 0.0;
            like += if same { 4.0 } else { 0.0 } + if genre { 3.0 } else { 0.0 } + shared * 1.5;
            if seed.year > 0 && t.year > 0 {
                like += match (seed.year - t.year).abs() {
                    0..=3 => 1.5,
                    4..=8 => 0.7,
                    _ => 0.0,
                };
            }
            if seed.bpm > 0 && t.bpm > 0 && (seed.bpm - t.bpm).abs() <= 8 {
                like += 1.0;
            }
            // Só ano ou ritmo iguais é pouco para chamar de parecida.
            if !(same || genre || shared > 0.0) && like < 2.5 {
                return None;
            }
            like += if t.liked { 0.5 } else { 0.0 };
            like += (noise(t.id, dice) % 1000) as f64 / 1000.0 * 2.0;
            Some((like, t))
        })
        .collect();
    pool.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));

    let mut out = vec![seed.id];
    let mut last: Vec<String> = artists.of(seed.id).first().map(|a| artists::key(a)).into_iter().collect();
    while out.len() < SIZE && !pool.is_empty() {
        let lead = |t: &Track| artists.of(t.id).first().map(|a| artists::key(a)).unwrap_or_default();
        // A melhor que não repita quem acabou de tocar; só com ele, segue assim mesmo.
        let at = pool.iter().position(|(_, t)| last.last() != Some(&lead(t))).unwrap_or(0);
        let (_, t) = pool.remove(at);
        last.push(lead(t));
        out.push(t.id);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, artist: &str, genre: &str, year: i64) -> Track {
        Track { id, title: format!("T{id}"), artist: artist.into(), genre: genre.into(), year, ..Default::default() }
    }

    #[test]
    fn similar_songs_come_and_strangers_do_not() {
        let mut t = vec![track(1, "A", "Rock", 1994), track(2, "A", "", 0), track(3, "B", "Rock; Pop", 1995), track(4, "C", "Samba", 1960), track(5, "D", "", 1994)];
        t.push(Track { missing: true, ..track(6, "A", "Rock", 1994) });
        t.push(track(7, "E", "", 0));
        let i = Index::build(&t, &Default::default());
        let got = build(&t[0], &t, &i, &HashMap::from([(1, vec![1, 7])]), 1);
        assert_eq!(got[0], 1);
        let rest: HashSet<i64> = got[1..].iter().copied().collect();
        assert_eq!(rest, HashSet::from([2, 3, 7]), "mesmo artista, mesmo gênero e mesma playlist");
    }

    #[test]
    fn it_varies_and_mixes_the_artists() {
        let mut t: Vec<Track> = (0..60).map(|i| track(i, "A", "Rock", 1990)).collect();
        t.extend((60..120).map(|i| track(i, "B", "Rock", 1990)));
        let i = Index::build(&t, &Default::default());
        let one = build(&t[0], &t, &i, &HashMap::new(), 1);
        assert_eq!(one.len(), SIZE);
        assert_ne!(one, build(&t[0], &t, &i, &HashMap::new(), 2));
        assert_eq!(one, build(&t[0], &t, &i, &HashMap::new(), 1));
        assert!(one[1..12].windows(2).any(|w| (w[0] < 60) != (w[1] < 60)), "não emenda um artista só");
        assert_eq!(one.iter().collect::<HashSet<_>>().len(), SIZE, "sem repetir");
    }
}
