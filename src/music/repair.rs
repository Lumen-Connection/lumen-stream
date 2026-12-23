//! Conserto da biblioteca: arquivos que mudaram de lugar e músicas repetidas.
//! Aqui só se procura e se junta no banco; mandar arquivo à Lixeira é da tela, com
//! a confirmação da pessoa.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::params;

use super::library::{Library, Track, bump};
use super::{artists, scan, titles};

/// Quanto duas cópias da mesma gravação podem diferir.
const SAME_MS: i64 = 2_500;

#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub id: i64,
    pub title: String,
    pub old: String,
    pub new: String,
    /// A varredura já a pôs de novo na biblioteca, como outra música.
    pub twin: Option<i64>,
}

fn file_key(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_lowercase()
}

/// O mesmo caminho pode vir com barras e maiúsculas diferentes.
fn norm(p: &str) -> String {
    p.replace('\\', "/").to_lowercase()
}

fn close(a: i64, b: i64) -> bool {
    a == 0 || b == 0 || (a - b).abs() <= SAME_MS
}

/// Procura nas pastas os arquivos que sumiram. O nome do arquivo tem de ser o
/// mesmo; com mais de um candidato, só vale se a duração apontar um único.
pub fn find_moved(lib: &Library, roots: &[PathBuf]) -> Vec<Moved> {
    let tracks = lib.tracks();
    let by_path: HashMap<String, &Track> = tracks.iter().map(|t| (norm(&t.path), t)).collect();
    let lost: Vec<&Track> = tracks.iter().filter(|t| !Path::new(&t.path).is_file()).collect();
    if lost.is_empty() {
        return Vec::new();
    }
    let mut files: HashMap<String, Vec<String>> = HashMap::new();
    let on_disk = roots.iter().flat_map(|r| scan::find_audio(r)).map(|p| p.to_string_lossy().into_owned());
    let known = tracks.iter().filter(|t| Path::new(&t.path).is_file()).map(|t| t.path.clone());
    for p in known.chain(on_disk) {
        let list = files.entry(file_key(&p)).or_default();
        if !list.iter().any(|x| norm(x) == norm(&p)) {
            list.push(p);
        }
    }
    let mut taken = std::collections::HashSet::new();
    let mut out = Vec::new();
    for t in lost {
        let Some(found) = files.get(&file_key(&t.path)) else { continue };
        let fits: Vec<&String> = found
            .iter()
            .filter(|p| {
                let ms = by_path.get(&norm(p)).map_or_else(|| scan::read(Path::new(p)).duration_ms, |x| x.duration_ms);
                close(t.duration_ms, ms)
            })
            .collect();
        if let [only] = fits[..] {
            if taken.insert(only.clone()) {
                out.push(Moved {
                    id: t.id,
                    title: t.title.clone(),
                    old: t.path.clone(),
                    new: only.clone(),
                    twin: by_path.get(&norm(only)).map(|x| x.id),
                });
            }
        }
    }
    out
}

/// Aponta a música para o lugar novo, com as curtidas e playlists que tinha.
pub fn relink(lib: &Library, m: &Moved) -> rusqlite::Result<()> {
    if let Some(twin) = m.twin {
        merge(lib, m.id, twin)?;
    }
    lib.set_path(&m.old, &m.new);
    Ok(())
}

/// Grupos da mesma música. Em cada um, a que vale manter vem primeiro.
pub fn duplicates(tracks: &[Track]) -> Vec<Vec<i64>> {
    let mut groups: HashMap<(String, String), Vec<&Track>> = HashMap::new();
    for t in tracks.iter().filter(|t| !t.missing) {
        let (title, artist) = titles::clean(&t.title, &t.artist);
        let first = artists::split(&artist, &Default::default(), &Default::default());
        let who = first.first().map(|a| artists::key(a)).unwrap_or_default();
        groups.entry((artists::key(&title), who)).or_default().push(t);
    }
    let mut out: Vec<Vec<&Track>> = Vec::new();
    for (_, mut list) in groups {
        // Sem duração não dá para saber se é a mesma gravação.
        list.retain(|t| t.duration_ms > 0);
        list.sort_by_key(|t| t.duration_ms);
        for run in list.chunk_by(|a, b| b.duration_ms - a.duration_ms <= SAME_MS).filter(|r| r.len() > 1) {
            let mut run = run.to_vec();
            run.sort_by_key(|t| {
                let size = std::fs::metadata(&t.path).map_or(0, |m| m.len());
                (!lossless(&t.path), std::cmp::Reverse(size), t.id)
            });
            out.push(run);
        }
    }
    out.sort_by_key(|g| artists::key(&g[0].title));
    out.into_iter().map(|g| g.iter().map(|t| t.id).collect()).collect()
}

fn lossless(path: &str) -> bool {
    let p = path.to_lowercase();
    [".flac", ".wav", ".aiff", ".aif", ".ape", ".wv"].iter().any(|e| p.ends_with(e))
}

/// `gone` sai da biblioteca e deixa o que tinha para `keep`: reproduções, curtida,
/// playlists, histórico e clipe.
pub fn merge(lib: &Library, keep: i64, gone: i64) -> rusqlite::Result<()> {
    if keep == gone {
        return Ok(());
    }
    let tx = lib.conn.unchecked_transaction()?;
    let p = params![keep, gone];
    tx.execute(
        "UPDATE tracks SET \
            play_count = play_count + (SELECT play_count FROM tracks WHERE id = ?2), \
            last_played_at = MAX(last_played_at, (SELECT last_played_at FROM tracks WHERE id = ?2)), \
            added_at = MIN(added_at, (SELECT added_at FROM tracks WHERE id = ?2)), \
            liked_at = MAX(liked_at, (SELECT liked_at FROM tracks WHERE id = ?2)), \
            liked = MAX(liked, (SELECT liked FROM tracks WHERE id = ?2)) \
         WHERE id = ?1 AND EXISTS (SELECT 1 FROM tracks WHERE id = ?2)",
        p,
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) \
         SELECT playlist_id, ?1, position, added_at FROM playlist_tracks WHERE track_id = ?2",
        p,
    )?;
    tx.execute("UPDATE plays SET track_id = ?1 WHERE track_id = ?2", p)?;
    tx.execute("UPDATE OR IGNORE clips SET track_id = ?1 WHERE track_id = ?2", p)?;
    tx.execute("DELETE FROM tracks WHERE id = ?1", [gone])?;
    tx.commit()?;
    bump();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn add(lib: &Library, title: &str, path: &str, ms: i64) -> i64 {
        let t = NewTrack { title: title.into(), artist: "Banda".into(), path: path.into(), duration_ms: ms, ..Default::default() };
        lib.add_track(&t).unwrap().0
    }

    #[test]
    fn a_moved_file_keeps_likes_and_playlists() {
        let d = tempfile::tempdir().unwrap();
        let new = d.path().join("nova/Uma.mp3");
        std::fs::create_dir(d.path().join("nova")).unwrap();
        std::fs::write(&new, "x").unwrap();
        let lib = Library::in_memory();
        let old = add(&lib, "Uma", "C:\\velha\\uma.mp3", 0);
        lib.set_liked(old, true);
        let p = lib.create_playlist("P").unwrap();
        lib.add_to_playlist(p, &[old]);
        lib.mark_played(old);
        // A varredura já tinha trazido a mesma como nova.
        let twin = add(&lib, "Uma", &new.to_string_lossy(), 0);
        lib.mark_played(twin);
        let found = find_moved(&lib, &[d.path().to_path_buf()]);
        assert_eq!((found.len(), found[0].id, found[0].twin), (1, old, Some(twin)));
        relink(&lib, &found[0]).unwrap();
        let all = lib.tracks();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].id, all[0].liked, all[0].play_count, all[0].missing), (old, true, 2, false));
        assert_eq!(all[0].path, new.to_string_lossy());
        assert_eq!(lib.playlist_tracks(p), [old]);
        assert!(find_moved(&lib, &[d.path().to_path_buf()]).is_empty());
    }

    #[test]
    fn two_candidates_are_not_guessed() {
        let d = tempfile::tempdir().unwrap();
        for sub in ["a", "b"] {
            std::fs::create_dir(d.path().join(sub)).unwrap();
            std::fs::write(d.path().join(sub).join("Faixa 1.mp3"), "x").unwrap();
        }
        let lib = Library::in_memory();
        add(&lib, "Faixa 1", "/sumiu/Faixa 1.mp3", 0);
        assert!(find_moved(&lib, &[d.path().to_path_buf()]).is_empty());
    }

    #[test]
    fn duplicates_need_the_same_song_and_length() {
        let lib = Library::in_memory();
        let mp3 = add(&lib, "Banda - Uma (Official Video)", "/m/1.mp3", 200_000);
        let flac = add(&lib, "Uma", "/m/2.flac", 201_000);
        add(&lib, "Uma (Live)", "/m/3.mp3", 200_000);
        add(&lib, "Uma", "/m/4.mp3", 320_000);
        add(&lib, "Uma", "/m/5.mp3", 0);
        assert_eq!(duplicates(&lib.tracks()), [vec![flac, mp3]], "sem perdas primeiro");
        merge(&lib, flac, mp3).unwrap();
        assert!(duplicates(&lib.tracks()).is_empty());
    }

    #[test]
    fn merging_moves_the_history_and_never_eats_itself() {
        let lib = Library::in_memory();
        let (a, b) = (add(&lib, "A", "/a", 1), add(&lib, "B", "/b", 1));
        let p = lib.create_playlist("P").unwrap();
        lib.add_to_playlist(p, &[a, b]);
        lib.add_play(b, 1_000, 5_000, 1);
        merge(&lib, a, a).unwrap();
        assert_eq!(lib.tracks().len(), 2);
        merge(&lib, a, b).unwrap();
        assert_eq!(lib.playlist_tracks(p), [a]);
        assert_eq!(lib.plays_between(0, 2_000)[0].track, a);
    }
}
