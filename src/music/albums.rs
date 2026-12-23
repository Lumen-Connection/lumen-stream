//! Álbuns: na ordem do disco, e sem misturar discos de mesmo nome de artistas
//! diferentes ("Greatest Hits").

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use super::artists::{self, key};
use super::library::Track;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub key: String,
    pub name: String,
    /// Vazio numa coletânea de vários artistas.
    pub artist: String,
    /// Na ordem do disco.
    pub tracks: Vec<i64>,
    pub ms: i64,
    pub year: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    /// Em ordem alfabética.
    pub list: Vec<Album>,
    by_key: HashMap<String, usize>,
    by_track: HashMap<i64, usize>,
}

/// Disco, faixa e, sem número, o nome do arquivo, que costuma começar por ele.
pub fn order(t: &Track) -> (i64, bool, i64, String) {
    (t.disc_no.max(1), t.track_no == 0, t.track_no, t.path.to_lowercase())
}

/// Cada faixa com número próprio e três ou mais artistas: é uma coletânea.
fn compilation(tracks: &[&Track], main: &impl Fn(&Track) -> String) -> bool {
    let numbers: HashSet<(i64, i64)> = tracks.iter().map(|t| (t.disc_no.max(1), t.track_no)).collect();
    let people: HashSet<String> = tracks.iter().map(|t| key(&main(t))).collect();
    people.len() > 2 && tracks.iter().all(|t| t.track_no > 0) && numbers.len() == tracks.len()
}

impl Index {
    pub fn build(tracks: &[Track], artists: &artists::Index) -> Self {
        let main = |t: &Track| artists.of(t.id).first().cloned().unwrap_or_else(|| t.artist.clone());
        let mut names: BTreeMap<String, Vec<&Track>> = BTreeMap::new();
        for t in tracks.iter().filter(|t| !t.album.trim().is_empty()) {
            names.entry(key(&t.album)).or_default().push(t);
        }
        let mut list = Vec::new();
        for (name_key, all) in names {
            let mut parts: BTreeMap<String, (String, Vec<&Track>)> = BTreeMap::new();
            let (tagged, loose): (Vec<&Track>, Vec<&Track>) = all.into_iter().partition(|t| !t.album_artist.is_empty());
            for t in tagged {
                let who = &t.album_artist;
                parts.entry(key(who)).or_insert_with(|| (who.clone(), vec![])).1.push(t);
            }
            let mut folders: BTreeMap<Option<&Path>, Vec<&Track>> = BTreeMap::new();
            for t in loose {
                folders.entry(Path::new(&t.path).parent()).or_default().push(t);
            }
            for (_, group) in folders {
                let mixed = compilation(&group, &main);
                for t in group {
                    let who = if mixed { String::new() } else { main(t) };
                    parts.entry(key(&who)).or_insert_with(|| (who, vec![])).1.push(t);
                }
            }
            for (who_key, (artist, mut tracks)) in parts {
                tracks.sort_by_cached_key(|t| order(t));
                list.push(Album {
                    key: format!("{name_key}|{who_key}"),
                    name: tracks[0].album.clone(),
                    artist,
                    ms: tracks.iter().map(|t| t.duration_ms).sum(),
                    year: tracks.iter().map(|t| t.year).max().unwrap_or(0),
                    tracks: tracks.iter().map(|t| t.id).collect(),
                });
            }
        }
        let by_key = list.iter().enumerate().map(|(i, a)| (a.key.clone(), i)).collect();
        let by_track = list.iter().enumerate().flat_map(|(i, a)| a.tracks.iter().map(move |t| (*t, i))).collect();
        Index { list, by_key, by_track }
    }

    pub fn get(&self, key: &str) -> Option<&Album> {
        self.by_key.get(key).map(|i| &self.list[*i])
    }

    pub fn of(&self, track: i64) -> Option<&Album> {
        self.by_track.get(&track).map(|i| &self.list[*i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, artist: &str, album: &str, path: &str, no: i64) -> Track {
        Track { id, artist: artist.into(), album: album.into(), path: path.into(), track_no: no, ..Default::default() }
    }

    fn build(tracks: &[Track]) -> Index {
        Index::build(tracks, &artists::Index::build(tracks, &Default::default()))
    }

    #[test]
    fn discs_play_in_their_own_order() {
        let mut second = t(4, "A", "D", "/d/0.mp3", 1);
        second.disc_no = 2;
        let i = build(&[t(1, "A", "D", "/d/z.mp3", 2), t(2, "A", "D", "/d/a.mp3", 10), t(3, "A", "d", "/d/b.mp3", 0), second]);
        assert_eq!(i.list.len(), 1);
        assert_eq!(i.list[0].tracks, [1, 2, 3, 4], "número, não texto; sem número vai ao fim do disco");
        assert_eq!(i.of(3).unwrap().key, i.list[0].key);
    }

    #[test]
    fn same_name_by_different_artists_is_two_albums() {
        let i = build(&[
            t(1, "Queen", "Greatest Hits", "/b/1.mp3", 0),
            t(2, "ABBA", "Greatest Hits", "/b/2.mp3", 0),
            t(3, "Queen, David Bowie", "Greatest Hits", "/b/3.mp3", 0),
            t(4, "", "", "/b/4.mp3", 0),
        ]);
        assert_eq!(i.list.len(), 2);
        assert_eq!(i.of(1).unwrap().tracks, [1, 3], "a parceria fica com o artista principal");
        assert!(i.of(4).is_none());
    }

    #[test]
    fn compilations_stay_together() {
        let i = build(&[t(1, "A", "Trilha", "/t/1.mp3", 1), t(2, "B", "Trilha", "/t/2.mp3", 2), t(3, "C", "Trilha", "/t/3.mp3", 3)]);
        assert_eq!((i.list.len(), i.list[0].artist.as_str()), (1, ""));
        let mut tagged = [t(1, "A", "X", "/1/a.mp3", 0), t(2, "B", "X", "/2/b.mp3", 0)];
        for t in &mut tagged {
            t.album_artist = "Vários".into();
        }
        assert_eq!(build(&tagged).list.len(), 1, "o artista do álbum manda, mesmo em pastas diferentes");
    }
}
