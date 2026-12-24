//! O que o celular recebe (`snapshot`) e o que ele devolve (`apply_push`).
//!
//! Regras de conflito: curtida vale a mais recente; reproduções somam; playlist
//! criada no celular é dele, e as do computador ele não altera.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::music::library::{Library, now_ms, parse_ids};

pub const PROTO: i64 = 1;

pub fn snapshot(lib: &Library, server_id: &str) -> rusqlite::Result<Value> {
    let conn = &lib.conn;
    let playlists: Vec<Value> = conn
        .prepare(
            "SELECT p.id, p.name, p.cover_color1, p.cover_color2, p.cover_image, p.sort_mode, p.created_at, \
             COALESCE(f.name, '') FROM playlists p LEFT JOIN playlist_folders f ON f.id = p.folder_id \
             WHERE p.id <> 0 ORDER BY p.id",
        )?
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "name": r.get::<_, String>(1)?,
                "coverColor1": r.get::<_, String>(2)?,
                "coverColor2": r.get::<_, String>(3)?,
                "hasCoverImage": !r.get::<_, String>(4)?.is_empty(),
                "sortMode": r.get::<_, String>(5)?,
                "createdAt": r.get::<_, i64>(6)?,
                "folder": r.get::<_, String>(7)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let tracks: Vec<Value> = conn
        .prepare(
            "SELECT id, title, artist, file_path, owner_playlist_id, duration_ms, cover_color1, \
             cover_color2, liked, liked_at, added_at, play_count, last_played_at, missing \
             FROM tracks ORDER BY id",
        )?
        .query_map([], |r| {
            // O caminho não sai daqui: não serve ao celular e revelaria o disco.
            let file = std::fs::metadata(r.get::<_, String>(3)?).ok().filter(|m| m.is_file());
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "artist": r.get::<_, String>(2)?,
                "ownerPlaylistId": r.get::<_, Option<i64>>(4)?,
                "durationMs": r.get::<_, i64>(5)?,
                "coverColor1": r.get::<_, String>(6)?,
                "coverColor2": r.get::<_, String>(7)?,
                "liked": r.get::<_, i64>(8)? != 0,
                "likedAt": r.get::<_, i64>(9)?,
                "addedAt": r.get::<_, i64>(10)?,
                "playCount": r.get::<_, i64>(11)?,
                "lastPlayedAt": r.get::<_, i64>(12)?,
                "missing": r.get::<_, i64>(13)? != 0 || file.is_none(),
                "fileSize": file.as_ref().map_or(0, |m| m.len()),
                "fileMtime": file.as_ref().map_or(0, mtime),
            }))
        })?
        .collect::<Result<_, _>>()?;

    let links: Vec<Value> = conn
        .prepare(
            "SELECT playlist_id, track_id, position, added_at FROM playlist_tracks \
             ORDER BY playlist_id, position",
        )?
        .query_map([], |r| {
            Ok(json!({
                "playlistId": r.get::<_, i64>(0)?,
                "trackId": r.get::<_, i64>(1)?,
                "position": r.get::<_, i64>(2)?,
                "addedAt": r.get::<_, i64>(3)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let mut root = json!({
        "serverId": server_id,
        "proto": PROTO,
        "generatedAt": now_ms(),
        "playlists": playlists,
        "tracks": tracks,
        "playlistTracks": links,
    });
    let state = conn
        .query_row(
            "SELECT current_track_id, position_ms, shuffle, repeat_mode, context_ids, \
             user_queue_ids, context_index, context_name FROM playback_state WHERE id = 1",
            [],
            |r| {
                Ok(json!({
                    "currentTrackId": r.get::<_, i64>(0)?,
                    "positionMs": r.get::<_, i64>(1)?,
                    "shuffle": r.get::<_, i64>(2)? != 0,
                    "repeatMode": r.get::<_, i64>(3)?,
                    "contextIds": parse_ids(&r.get::<_, String>(4)?),
                    "userQueueIds": parse_ids(&r.get::<_, String>(5)?),
                    "contextIndex": r.get::<_, i64>(6)?,
                    "contextName": r.get::<_, String>(7)?,
                }))
            },
        )
        .optional()?;
    if let Some(s) = state {
        root["playbackState"] = s;
    }
    Ok(root)
}

/// Escutas mais antigas que isto não ajudam o celular a sugerir nada.
const MAX_PLAYS: i64 = 20_000;

/// O que se sabe das músicas além do que a primeira versão do protocolo levava: som,
/// arquivo, letra, créditos e, se a pessoa deixou, o histórico. À parte porque pesa e
/// muda pouco: com o mesmo `rev`, responde só que nada mudou.
pub fn extras(lib: &Library, device: &str, history: bool, rev: &str) -> rusqlite::Result<Value> {
    let conn = &lib.conn;
    let facts: Vec<Value> = conn
        .prepare(
            "SELECT t.id, t.album, t.album_artist, t.genre, t.year, t.bpm, t.track_no, t.disc_no, \
             COALESCE(f.bpm, 0), COALESCE(f.song_key, ''), COALESCE(f.energy, 0), COALESCE(f.start_ms, 0), \
             COALESCE(f.end_ms, 0), COALESCE(f.cutoff_hz, 0), COALESCE(f.sound_stamp, '') = 'ok', \
             COALESCE(f.codec, ''), COALESCE(f.kbps, 0), COALESCE(f.sample_rate, 0), COALESCE(f.bits, 0) \
             FROM tracks t LEFT JOIN track_facts f ON f.track_id = t.id ORDER BY t.id",
        )?
        .query_map([], |r| {
            let bpm = match r.get::<_, i64>(5)? {
                0 => r.get::<_, f64>(8)?.round() as i64,
                own => own,
            };
            Ok(json!({
                "trackId": r.get::<_, i64>(0)?,
                "album": r.get::<_, String>(1)?,
                "albumArtist": r.get::<_, String>(2)?,
                "genre": r.get::<_, String>(3)?,
                "year": r.get::<_, i64>(4)?,
                "bpm": bpm,
                "trackNo": r.get::<_, i64>(6)?,
                "discNo": r.get::<_, i64>(7)?,
                "key": r.get::<_, String>(9)?,
                "energy": r.get::<_, i64>(10)?,
                "startMs": r.get::<_, i64>(11)?,
                "endMs": r.get::<_, i64>(12)?,
                "cutoffHz": r.get::<_, i64>(13)?,
                "measured": r.get::<_, bool>(14)?,
                "codec": r.get::<_, String>(15)?,
                "kbps": r.get::<_, i64>(16)?,
                "sampleRate": r.get::<_, i64>(17)?,
                "bits": r.get::<_, i64>(18)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let lyrics: Vec<Value> = conn
        .prepare("SELECT track_id, body, translation FROM lyrics WHERE body <> '' ORDER BY track_id")?
        .query_map([], |r| {
            Ok(json!({ "trackId": r.get::<_, i64>(0)?, "body": r.get::<_, String>(1)?, "translation": r.get::<_, String>(2)? }))
        })?
        .collect::<Result<_, _>>()?;
    let credits: Vec<Value> = conn
        .prepare("SELECT track_id, body FROM credits ORDER BY track_id")?
        .query_map([], |r| {
            let list: Value = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(json!([]));
            Ok(json!({ "trackId": r.get::<_, i64>(0)?, "list": list }))
        })?
        .collect::<Result<_, _>>()?;
    let mut root = json!({ "facts": facts, "lyrics": lyrics, "credits": credits });
    if history {
        // As do próprio celular ele já tem.
        let plays: Vec<Value> = conn
            .prepare(
                "SELECT id, track_id, title, artist, album, played_at, listened_ms, plays FROM plays \
                 WHERE device <> ?1 ORDER BY played_at DESC, id DESC LIMIT ?2",
            )?
            .query_map(params![device, MAX_PLAYS], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "trackId": r.get::<_, i64>(1)?,
                    "title": r.get::<_, String>(2)?,
                    "artist": r.get::<_, String>(3)?,
                    "album": r.get::<_, String>(4)?,
                    "at": r.get::<_, i64>(5)?,
                    "ms": r.get::<_, i64>(6)?,
                    "plays": r.get::<_, i64>(7)?,
                }))
            })?
            .collect::<Result<_, _>>()?;
        root["plays"] = json!(plays);
    }
    let now = super::hash_token(&root.to_string());
    if now == rev {
        return Ok(json!({ "rev": now, "unchanged": true }));
    }
    root["rev"] = json!(now);
    Ok(root)
}

pub fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// Aplica o que veio do celular, tudo ou nada. Repetir o mesmo envio (a resposta
/// se perdeu no caminho) não duplica playlist.
pub fn apply_push(lib: &Library, device: &str, push: &Value) -> rusqlite::Result<Value> {
    let tx = lib.conn.unchecked_transaction()?;
    let mut skipped: Vec<i64> = Vec::new();
    let mut created: Vec<Value> = Vec::new();

    for like in items(push, "likes") {
        let track = int(&like["trackId"]);
        if !track_exists(&tx, track) {
            skipped.push(track);
            continue;
        }
        let at = int(&like["likedAt"]);
        tx.execute(
            "UPDATE tracks SET liked = ?1, liked_at = ?2 WHERE id = ?3 AND ?2 > liked_at",
            params![like["liked"].as_bool().unwrap_or(false) as i64, at, track],
        )?;
    }

    for play in items(push, "playCounts") {
        let (track, delta) = (int(&play["trackId"]), int(&play["delta"]));
        if delta <= 0 {
            continue;
        }
        if !track_exists(&tx, track) {
            skipped.push(track);
            continue;
        }
        tx.execute(
            "UPDATE tracks SET play_count = play_count + ?1, \
             last_played_at = MAX(last_played_at, ?2) WHERE id = ?3",
            params![delta, int(&play["lastPlayedAt"]), track],
        )?;
        // No histórico, o celular só conta quantas vezes e a última: a data é essa
        // e o tempo é o da música inteira.
        let at = match int(&play["lastPlayedAt"]) {
            0 => now_ms(),
            at => at,
        };
        tx.execute(
            "INSERT INTO plays (track_id, title, artist, album, played_at, listened_ms, plays, device) \
             SELECT id, title, artist, album, ?2, duration_ms * ?3, ?3, ?4 FROM tracks WHERE id = ?1",
            params![track, at, delta, device],
        )?;
    }

    for new in items(push, "newPlaylists") {
        let key = new["clientKey"].as_str().unwrap_or_default();
        if key.is_empty() {
            continue;
        }
        let meta = format!("client_playlist:{key}");
        let known = lib.meta(&meta).and_then(|s| s.parse::<i64>().ok());
        let id = match known {
            Some(id) => id,
            None => {
                let wanted = new["name"].as_str().unwrap_or_default().trim();
                if wanted.is_empty() {
                    continue;
                }
                tx.execute(
                    "INSERT INTO playlists (name, cover_color1, cover_color2, created_at, \
                     origin_device) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        free_name(&tx, wanted),
                        new["coverColor1"].as_str().unwrap_or("#e8a44a"),
                        new["coverColor2"].as_str().unwrap_or("#d45d5d"),
                        now_ms(),
                        device
                    ],
                )?;
                let id = tx.last_insert_rowid();
                lib.set_meta(&meta, &id.to_string());
                id
            }
        };
        // A chave sobrevive à playlist: se ela foi apagada no computador, o envio
        // repetido não pode falhar por referência inexistente.
        if playlist_exists(&tx, id) {
            replace_members(&tx, id, &new["trackIds"], &mut skipped)?;
        }
        created.push(json!({ "clientKey": key, "id": id }));
    }

    for m in items(push, "playlistMembership") {
        let id = int(&m["playlistId"]);
        let origin: Option<String> = tx
            .query_row("SELECT origin_device FROM playlists WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        if origin.as_deref() == Some(device) {
            replace_members(&tx, id, &m["trackIds"], &mut skipped)?;
        }
    }

    tx.execute(
        "UPDATE sync_devices SET last_sync_at = ?1 WHERE device_id = ?2",
        params![now_ms(), device],
    )?;
    tx.commit()?;
    crate::music::library::bump();
    Ok(json!({ "createdPlaylists": created, "skipped": skipped }))
}

fn items<'a>(push: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    push[key].as_array().into_iter().flatten()
}

fn int(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or(0)
}

fn track_exists(c: &Connection, id: i64) -> bool {
    c.query_row("SELECT 1 FROM tracks WHERE id = ?1", [id], |_| Ok(())).is_ok()
}

fn playlist_exists(c: &Connection, id: i64) -> bool {
    c.query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |_| Ok(())).is_ok()
}

fn replace_members(
    c: &Connection,
    playlist: i64,
    tracks: &Value,
    skipped: &mut Vec<i64>,
) -> rusqlite::Result<()> {
    c.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", [playlist])?;
    let mut position = 0;
    for track in tracks.as_array().into_iter().flatten().map(int) {
        if !track_exists(c, track) {
            skipped.push(track);
            continue;
        }
        position += 1024;
        c.execute(
            "INSERT OR REPLACE INTO playlist_tracks (playlist_id, track_id, position, added_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![playlist, track, position, now_ms()],
        )?;
    }
    Ok(())
}

/// Nome repetido vira "Nome (celular)", "Nome (celular 2)"…
fn free_name(c: &Connection, wanted: &str) -> String {
    let taken = |n: &str| {
        c.query_row("SELECT 1 FROM playlists WHERE name = ?1", [n], |_| Ok(())).is_ok()
    };
    [wanted.to_string(), format!("{wanted} (celular)")]
        .into_iter()
        .chain((2..).map(|i| format!("{wanted} (celular {i})")))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

pub fn track_file(lib: &Library, id: i64) -> Option<String> {
    lib.conn
        .query_row("SELECT file_path FROM tracks WHERE id = ?1", [id], |r| r.get(0))
        .ok()
        .filter(|p: &String| Path::new(p).is_file())
}

pub fn playlist_cover(lib: &Library, id: i64) -> Option<String> {
    lib.conn
        .query_row("SELECT cover_image FROM playlists WHERE id = ?1", [id], |r| r.get(0))
        .ok()
        .filter(|p: &String| Path::new(p).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn lib_with(n: usize) -> (Library, Vec<i64>) {
        let lib = Library::in_memory();
        let ids = (0..n)
            .map(|i| {
                let t = NewTrack { title: format!("t{i}"), path: format!("/m/{i}"), ..Default::default() };
                lib.add_track(&t).unwrap().0
            })
            .collect();
        (lib, ids)
    }

    #[test]
    fn newest_like_wins_and_plays_add_up() {
        let (lib, ids) = lib_with(1);
        let push = |liked: bool, at: i64| {
            let p = json!({"likes":[{"trackId":ids[0],"liked":liked,"likedAt":at}],
                           "playCounts":[{"trackId":ids[0],"delta":2,"lastPlayedAt":at}]});
            apply_push(&lib, "d", &p).unwrap();
            let t = lib.tracks().remove(0);
            (t.liked, t.play_count, t.last_played_at)
        };
        assert_eq!(push(true, 100), (true, 2, 100));
        assert_eq!(push(false, 50), (true, 4, 100), "curtida antiga não desfaz a nova");
        assert_eq!(push(false, 200), (false, 6, 200));
        // Cada envio também entra no histórico de escuta.
        let history: (i64, i64) = lib
            .conn
            .query_row("SELECT COUNT(*), SUM(plays) FROM plays", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(history, (3, 6));
    }

    #[test]
    fn repeated_push_does_not_duplicate_playlists() {
        let (lib, ids) = lib_with(2);
        lib.create_playlist("Treino").unwrap();
        let p = json!({"newPlaylists":[{"clientKey":"k","name":"Treino","trackIds":[ids[1],999,ids[0]]}]});
        let a = apply_push(&lib, "d", &p).unwrap();
        let b = apply_push(&lib, "d", &p).unwrap();
        assert_eq!(a["createdPlaylists"], b["createdPlaylists"]);
        assert_eq!(a["skipped"], json!([999]));
        let names: Vec<_> = lib.playlists().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Treino", "Treino (celular)"]);
        let id = a["createdPlaylists"][0]["id"].as_i64().unwrap();
        assert_eq!(lib.playlist_tracks(id), [ids[1], ids[0]]);
        // Apagada no computador: o reenvio é aceito e ela não ressuscita.
        lib.delete_playlist(id);
        apply_push(&lib, "d", &p).unwrap();
        assert_eq!(lib.playlists().len(), 1);
    }

    #[test]
    fn phone_only_edits_its_own_playlists() {
        let (lib, ids) = lib_with(1);
        let mine = lib.create_playlist("PC").unwrap();
        lib.add_to_playlist(mine, &ids);
        let new = json!({"newPlaylists":[{"clientKey":"k","name":"Cel","trackIds":ids}]});
        let r = apply_push(&lib, "d", &new).unwrap();
        let theirs = r["createdPlaylists"][0]["id"].as_i64().unwrap();
        let wipe = json!({"playlistMembership":[
            {"playlistId":mine,"trackIds":[]},{"playlistId":theirs,"trackIds":[]}]});
        apply_push(&lib, "outro", &wipe).unwrap();
        assert_eq!(lib.playlist_tracks(theirs), ids, "outro aparelho não mexe");
        apply_push(&lib, "d", &wipe).unwrap();
        assert_eq!((lib.playlist_tracks(mine).len(), lib.playlist_tracks(theirs).len()), (1, 0));
    }

    #[test]
    fn extras_carry_what_is_known_and_history_only_when_allowed() {
        use crate::music::analysis::Sound;
        let (lib, ids) = lib_with(1);
        lib.set_sound(ids[0], Some(&Sound { bpm: 119.6, key: "8A".into(), energy: 70, start_ms: 10, end_ms: 900, cutoff_hz: 20_000 }));
        lib.keep_net_lyrics(ids[0], Some("[00:01.00]verso"));
        lib.add_play(ids[0], 5, 1000, 1);
        apply_push(&lib, "cel", &json!({"playCounts":[{"trackId":ids[0],"delta":1,"lastPlayedAt":9}]})).unwrap();
        let x = extras(&lib, "cel", true, "").unwrap();
        let f = &x["facts"][0];
        assert_eq!((f["bpm"].as_i64(), f["key"].as_str(), f["measured"].as_bool()), (Some(120), Some("8A"), Some(true)));
        assert_eq!(x["lyrics"][0]["body"], "[00:01.00]verso");
        let at = |v: &Value| v["plays"].as_array().unwrap().iter().map(|p| p["at"].as_i64().unwrap()).collect::<Vec<_>>();
        assert_eq!(at(&x), [5], "as do próprio celular ficam de fora");
        assert_eq!(at(&extras(&lib, "outro", true, "").unwrap()), [9, 5]);
        assert!(!x.to_string().contains("/m/0"));
        let again = extras(&lib, "cel", true, x["rev"].as_str().unwrap()).unwrap();
        assert_eq!((again["unchanged"].as_bool(), again["facts"].is_null()), (Some(true), true));
        assert!(extras(&lib, "cel", false, "").unwrap()["plays"].is_null());
    }

    #[test]
    fn snapshot_has_the_fields_the_phone_reads_and_no_paths() {
        let (lib, ids) = lib_with(1);
        let p = lib.create_playlist("A").unwrap();
        lib.add_to_playlist(p, &ids);
        lib.save_playback(&Default::default());
        let s = snapshot(&lib, "srv").unwrap();
        assert_eq!((s["serverId"].as_str(), s["proto"].as_i64()), (Some("srv"), Some(1)));
        let t = &s["tracks"][0];
        assert_eq!((t["missing"].as_bool(), &t["ownerPlaylistId"]), (Some(true), &Value::Null));
        assert_eq!(s["playlistTracks"][0]["position"], 1024);
        assert!(s["playbackState"]["contextIds"].is_array());
        assert!(!s.to_string().contains("/m/0"));
    }
}
