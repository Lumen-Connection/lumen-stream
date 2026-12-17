//! Importação da biblioteca do antigo Lumen Music (`vinil.db`).
//!
//! O banco antigo **nunca é aberto no lugar**: só o ato de abrir um SQLite em
//! modo WAL já escreve ao lado dele. Trabalhamos numa cópia temporária, então o
//! Lumen Music continua funcionando como estava.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::library::{self, Library};

/// Marca no banco que a importação já foi feita (ou que não havia o que importar).
pub const DONE_KEY: &str = "legacy_import";

#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub tracks: usize,
    pub playlists: usize,
    pub devices: usize,
}

pub fn default_path() -> Option<PathBuf> {
    // Com os dados desviados (testes), só vale uma cópia posta lá dentro.
    if let Some(dir) = crate::paths::override_dir() {
        let p = dir.join("vinil.db");
        return p.exists().then_some(p);
    }
    // QStandardPaths::AppLocalDataLocation do app antigo (organização/aplicativo).
    let p = dirs::data_local_dir()?.join("VinilPlayer").join("Vinil Player").join("vinil.db");
    p.exists().then_some(p)
}

pub fn import(source: &Path, lib: &Library) -> Result<Imported, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let copy = dir.path().join("vinil.db");
    std::fs::copy(source, &copy).map_err(|e| e.to_string())?;
    // O que ainda não foi descarregado do WAL só existe no arquivo ao lado. O
    // `-shm` é só índice dele e o SQLite refaz.
    let wal = |p: &Path| PathBuf::from(format!("{}-wal", p.display()));
    if wal(source).exists() {
        std::fs::copy(wal(source), wal(&copy)).map_err(|e| e.to_string())?;
    }
    let old = Connection::open(&copy).map_err(|e| e.to_string())?;
    let has = |table: &str| {
        old.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1", [table], |_| Ok(()))
            .is_ok()
    };
    if !has("playlist_tracks") || !has("tracks") {
        return Err("banco do Lumen Music anterior à versão 2: abra o Lumen Music atual uma vez \
                    para ele se atualizar e tente de novo"
            .into());
    }
    copy_all(&old, lib, has("sync_devices")).map_err(|e| e.to_string())
}

fn copy_all(old: &Connection, lib: &Library, with_sync: bool) -> rusqlite::Result<Imported> {
    // Biblioteca vazia: os ids são mantidos, e o celular já pareado continua
    // reconhecendo as faixas. Senão, cada item ganha id novo e é mapeado.
    let keep_ids = lib.is_empty() && lib.playlists().is_empty();
    let tx = lib.conn.unchecked_transaction()?;
    let mut done = Imported::default();

    let mut playlists: HashMap<i64, i64> = HashMap::new();
    let origin = if with_sync { "origin_device" } else { "''" };
    let mut q = old.prepare(&format!(
        "SELECT id, name, cover_color1, cover_color2, cover_image, sort_mode, created_at, {origin} \
         FROM playlists WHERE id <> 0"
    ))?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (old_id, name): (i64, String) = (r.get(0)?, r.get(1)?);
        let existing =
            tx.query_row("SELECT id FROM playlists WHERE name = ?1", [&name], |x| x.get::<_, i64>(0));
        let id = match existing {
            Ok(id) => id,
            Err(_) => {
                tx.execute(
                    "INSERT INTO playlists (id, name, cover_color1, cover_color2, cover_image, \
                     sort_mode, created_at, origin_device) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![
                        keep_ids.then_some(old_id),
                        name,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, String>(7)?
                    ],
                )?;
                done.playlists += 1;
                tx.last_insert_rowid()
            }
        };
        playlists.insert(old_id, id);
    }

    let mut tracks: HashMap<i64, i64> = HashMap::new();
    let mut q = old.prepare(
        "SELECT id, title, artist, file_path, owner_playlist_id, duration_ms, cover_color1, \
         cover_color2, liked, liked_at, added_at, play_count, last_played_at, missing FROM tracks",
    )?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let old_id: i64 = r.get(0)?;
        let path = native_path(&r.get::<_, String>(3)?);
        // "Desconhecido" era o texto gravado na falta de artista; aqui isso é vazio
        // e a tela escolhe o rótulo no idioma certo.
        let artist = Some(r.get::<_, String>(2)?).filter(|a| a != "Desconhecido").unwrap_or_default();
        let owner = r.get::<_, Option<i64>>(4)?.and_then(|o| playlists.get(&o).copied());
        let n = tx.execute(
            "INSERT INTO tracks (id, title, artist, file_path, owner_playlist_id, duration_ms, \
             cover_color1, cover_color2, liked, liked_at, added_at, play_count, last_played_at, \
             missing) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14) \
             ON CONFLICT(file_path) DO UPDATE SET liked = MAX(liked, excluded.liked), \
                liked_at = MAX(liked_at, excluded.liked_at), \
                play_count = MAX(play_count, excluded.play_count), \
                last_played_at = MAX(last_played_at, excluded.last_played_at)",
            params![
                keep_ids.then_some(old_id),
                r.get::<_, String>(1)?,
                artist,
                path,
                owner,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, i64>(13)?
            ],
        )?;
        done.tracks += n;
        let id = tx.query_row("SELECT id FROM tracks WHERE file_path = ?1", [&path], |x| x.get(0))?;
        tracks.insert(old_id, id);
    }

    let mut q = old.prepare("SELECT playlist_id, track_id, position, added_at FROM playlist_tracks")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (Some(p), Some(t)) =
            (playlists.get(&r.get::<_, i64>(0)?), tracks.get(&r.get::<_, i64>(1)?))
        else {
            continue;
        };
        tx.execute(
            "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) \
             VALUES (?1,?2,?3,?4)",
            params![p, t, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?],
        )?;
    }

    // A identidade do servidor só vale junto com os ids: com ids novos, o celular
    // confundiria as faixas, então ele precisa parear de novo.
    if with_sync && keep_ids {
        let mut q = old.prepare("SELECT key, value FROM sync_meta")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            tx.execute(
                "INSERT OR REPLACE INTO sync_meta (key, value) VALUES (?1, ?2)",
                params![r.get::<_, String>(0)?, r.get::<_, String>(1)?],
            )?;
        }
        let mut q = old
            .prepare("SELECT device_id, name, token_hash, created_at, last_sync_at FROM sync_devices")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            done.devices += tx.execute(
                "INSERT OR REPLACE INTO sync_devices (device_id, name, token_hash, created_at, \
                 last_sync_at) VALUES (?1,?2,?3,?4,?5)",
                params![
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?
                ],
            )?;
        }
    }
    tx.commit()?;
    library::bump();
    Ok(done)
}

/// O Qt grava caminhos com `/`; no Windows o resto do app usa `\`. Sem igualar, o
/// mesmo arquivo entraria duas vezes na próxima varredura.
fn native_path(p: &str) -> String {
    if cfg!(windows) { p.replace('/', "\\") } else { p.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn old_db(path: &Path) -> Connection {
        let c = Connection::open(path).unwrap();
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
            CREATE TABLE playlists (id INTEGER PRIMARY KEY, name TEXT UNIQUE, cover_color1 TEXT,
                cover_color2 TEXT, cover_image TEXT, dir_name TEXT, sort_mode TEXT,
                created_at INTEGER, origin_device TEXT DEFAULT '');
            CREATE TABLE tracks (id INTEGER PRIMARY KEY, title TEXT, artist TEXT, file_path TEXT,
                owner_playlist_id INTEGER, duration_ms INTEGER, cover_color1 TEXT, cover_color2 TEXT,
                liked INTEGER, liked_at INTEGER, added_at INTEGER, play_count INTEGER,
                last_played_at INTEGER, missing INTEGER);
            CREATE TABLE playlist_tracks (playlist_id INTEGER, track_id INTEGER, position INTEGER,
                added_at INTEGER);
            CREATE TABLE sync_meta (key TEXT PRIMARY KEY, value TEXT);
            CREATE TABLE sync_devices (device_id TEXT PRIMARY KEY, name TEXT, token_hash TEXT,
                created_at INTEGER, last_sync_at INTEGER);
            INSERT INTO playlists VALUES (0,'(sem pasta)','','','','','custom',0,''),
                                         (5,'Rock','#1','#2','','Rock','custom',10,'');
            INSERT INTO tracks VALUES (40,'Um','Desconhecido','C:/m/um.mp3',5,1000,'#1','#2',1,99,1,7,50,0),
                                      (41,'Dois','Banda','C:/m/dois.mp3',NULL,2000,'#1','#2',0,0,2,0,0,0);
            INSERT INTO playlist_tracks VALUES (5,41,1024,0),(5,40,2048,0);
            INSERT INTO sync_meta VALUES ('server_id','srv');
            INSERT INTO sync_devices VALUES ('d1','Celular','hash',1,2);",
        )
        .unwrap();
        c
    }

    #[test]
    fn empty_library_keeps_ids_and_pairing_and_source_is_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("vinil.db");
        // A conexão fica aberta: parte dos dados ainda está só no WAL, como com o
        // Lumen Music rodando.
        let _open = old_db(&src);
        let before = std::fs::read(&src).unwrap();

        let lib = Library::in_memory();
        let got = import(&src, &lib).unwrap();
        assert_eq!(got, Imported { tracks: 2, playlists: 1, devices: 1 });
        assert_eq!(std::fs::read(&src).unwrap(), before);

        assert_eq!(lib.playlist_tracks(5), [41, 40]);
        let um = lib.tracks().into_iter().find(|t| t.id == 40).unwrap();
        assert_eq!((um.liked, um.play_count, um.artist.as_str()), (true, 7, ""));
        assert_eq!(um.path, native_path("C:/m/um.mp3"));
        assert_eq!(lib.meta("server_id").as_deref(), Some("srv"));
        assert_eq!(lib.devices()[0].name, "Celular");
    }

    #[test]
    fn existing_library_is_merged_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("vinil.db");
        drop(old_db(&src));
        let lib = Library::in_memory();
        let path = native_path("C:/m/um.mp3");
        let (mine, _) =
            lib.add_track(&NewTrack { title: "Meu".into(), path, ..Default::default() }).unwrap();
        let rock = lib.create_playlist("Rock").unwrap();

        import(&src, &lib).unwrap();
        import(&src, &lib).unwrap(); // repetir não duplica
        assert_eq!(lib.tracks().len(), 2);
        assert_eq!(lib.playlists().len(), 1);
        let um = lib.tracks().into_iter().find(|t| t.id == mine).unwrap();
        assert_eq!((um.title.as_str(), um.liked), ("Meu", true), "título do usuário fica, curtida soma");
        assert_eq!(lib.playlist_tracks(rock).len(), 2);
        assert!(lib.meta("server_id").is_none() && lib.devices().is_empty());
    }

    #[test]
    fn unknown_or_old_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("x.db");
        Connection::open(&src).unwrap().execute_batch("CREATE TABLE tracks (id INTEGER)").unwrap();
        let lib = Library::in_memory();
        assert!(import(&src, &lib).is_err());
        assert!(lib.is_empty());
    }
}
