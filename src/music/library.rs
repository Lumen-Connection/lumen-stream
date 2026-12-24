//! Biblioteca de música: faixas, playlists, curtidas e estado da reprodução.
//!
//! Mora no mesmo `lumen.db` do histórico, com o **mesmo esquema** que o Lumen
//! Music usava. Isso é proposital: a importação preserva os ids e a
//! sincronização com o celular (que identifica faixas por id) continua valendo.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use super::clip::Clip;
use rusqlite::{Connection, OptionalExtension, Row, params};

/// Época de escrita da biblioteca; mesma ideia de `db::database::history_epoch`:
/// qualquer thread que grave incrementa **depois** da escrita, e a UI recarrega.
static EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

pub fn bump() {
    EPOCH.fetch_add(1, Ordering::Release);
}

/// Espaço entre posições vizinhas numa playlist: permite inserir no meio sem
/// renumerar tudo.
const GAP: i64 = 1024;

const GRADIENTS: [(&str, &str); 10] = [
    ("#e8a44a", "#d45d5d"),
    ("#8b5cf6", "#ec4899"),
    ("#06b6d4", "#3b82f6"),
    ("#10b981", "#0ea5e9"),
    ("#f43f5e", "#f59e0b"),
    ("#6366f1", "#06b6d4"),
    ("#a855f7", "#6366f1"),
    ("#14b8a6", "#84cc16"),
    ("#f97316", "#ec4899"),
    ("#3b82f6", "#8b5cf6"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub path: String,
    pub duration_ms: i64,
    pub color1: String,
    pub color2: String,
    pub liked: bool,
    pub liked_at: i64,
    pub added_at: i64,
    pub play_count: i64,
    pub last_played_at: i64,
    pub missing: bool,
    pub genre: String,
    pub year: i64,
    /// Posição no disco; 0 = o arquivo não diz.
    pub track_no: i64,
    pub disc_no: i64,
    pub bpm: i64,
    /// Artista do álbum, quando difere do da música (coletâneas, parcerias).
    pub album_artist: String,
}

/// Dados de um arquivo prestes a entrar na biblioteca.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub path: String,
    pub duration_ms: i64,
    pub liked: bool,
    pub extra: Extra,
}

/// O que ordena, filtra e agrupa, além do nome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub genre: String,
    pub year: i64,
    pub track_no: i64,
    pub disc_no: i64,
    pub bpm: i64,
    pub album_artist: String,
    /// O arquivo já foi lido. Falso em quem veio de um banco antigo.
    pub read: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub color1: String,
    pub color2: String,
    pub cover_image: String,
    pub created_at: i64,
    /// Quando foi fixada na barra lateral; 0 = não está.
    pub pinned_at: i64,
    /// Pasta em que está; 0 = nenhuma.
    pub folder: i64,
    pub count: usize,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub closed: bool,
}

/// O que sobrevive ao fechamento do app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedPlayback {
    pub track: Option<i64>,
    pub position_ms: i64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: u8,
    pub context: Vec<i64>,
    pub context_index: i64,
    pub context_name: String,
    pub user_queue: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub last_sync_at: i64,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub struct Library {
    pub conn: Connection,
}

const TRACK_COLS: &str = "id, title, artist, album, file_path, duration_ms, cover_color1, \
     cover_color2, liked, liked_at, added_at, play_count, last_played_at, missing, \
     genre, year, track_no, disc_no, bpm, album_artist";

fn track_from(row: &Row) -> rusqlite::Result<Track> {
    Ok(Track {
        id: row.get(0)?,
        title: row.get(1)?,
        artist: row.get(2)?,
        album: row.get(3)?,
        path: row.get(4)?,
        duration_ms: row.get(5)?,
        color1: row.get(6)?,
        color2: row.get(7)?,
        liked: row.get::<_, i64>(8)? != 0,
        liked_at: row.get(9)?,
        added_at: row.get(10)?,
        play_count: row.get(11)?,
        last_played_at: row.get(12)?,
        missing: row.get::<_, i64>(13)? != 0,
        genre: row.get(14)?,
        year: row.get(15)?,
        track_no: row.get(16)?,
        disc_no: row.get(17)?,
        bpm: row.get(18)?,
        album_artist: row.get(19)?,
    })
}

impl Library {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                cover_color1 TEXT NOT NULL DEFAULT '#e8a44a',
                cover_color2 TEXT NOT NULL DEFAULT '#d45d5d',
                cover_image TEXT NOT NULL DEFAULT '',
                sort_mode TEXT NOT NULL DEFAULT 'custom',
                created_at INTEGER NOT NULL DEFAULT 0,
                origin_device TEXT NOT NULL DEFAULT '',
                pinned_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                file_path TEXT NOT NULL UNIQUE,
                owner_playlist_id INTEGER REFERENCES playlists(id) ON DELETE SET NULL,
                duration_ms INTEGER NOT NULL DEFAULT 0,
                cover_color1 TEXT NOT NULL DEFAULT '#e8a44a',
                cover_color2 TEXT NOT NULL DEFAULT '#d45d5d',
                liked INTEGER NOT NULL DEFAULT 0,
                liked_at INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL DEFAULT 0,
                play_count INTEGER NOT NULL DEFAULT 0,
                last_played_at INTEGER NOT NULL DEFAULT 0,
                missing INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS playlist_tracks (
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                added_at INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (playlist_id, track_id)
            ) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS idx_pt_order ON playlist_tracks(playlist_id, position);
            CREATE INDEX IF NOT EXISTS idx_pt_track ON playlist_tracks(track_id);
            CREATE TABLE IF NOT EXISTS playback_state (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                current_track_id INTEGER NOT NULL DEFAULT 0,
                position_ms INTEGER NOT NULL DEFAULT 0,
                volume REAL NOT NULL DEFAULT 0.8,
                shuffle INTEGER NOT NULL DEFAULT 0,
                repeat_mode INTEGER NOT NULL DEFAULT 0,
                muted INTEGER NOT NULL DEFAULT 0,
                context_ids TEXT NOT NULL DEFAULT '',
                user_queue_ids TEXT NOT NULL DEFAULT '',
                context_index INTEGER NOT NULL DEFAULT -1,
                context_name TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS sync_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS sync_devices (
                device_id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                token_hash TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT 0,
                last_sync_at INTEGER NOT NULL DEFAULT 0
            );
            -- Downloads pedidos por uma importação: quando o arquivo chega, a faixa
            -- entra na playlist. Fica no banco para sobreviver ao app fechar.
            CREATE TABLE IF NOT EXISTS playlist_wants (
                url TEXT NOT NULL,
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                position INTEGER NOT NULL DEFAULT 0,
                title TEXT NOT NULL DEFAULT '',
                artist TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (url, playlist_id)
            );
            -- Histórico de escuta (retrospectiva). Sem chave estrangeira: o registro
            -- sobrevive à faixa. Só existe neste computador.
            CREATE TABLE IF NOT EXISTS plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                played_at INTEGER NOT NULL,
                listened_ms INTEGER NOT NULL DEFAULT 0,
                plays INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_plays_at ON plays(played_at);
            -- Clipe de cada música. Só existe neste computador: não vai para o celular.
            CREATE TABLE IF NOT EXISTS clips (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                file_path TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                fps_num INTEGER NOT NULL,
                fps_den INTEGER NOT NULL,
                seen_at INTEGER NOT NULL DEFAULT 0,
                keep INTEGER NOT NULL DEFAULT 0
            );
            -- Correções da separação de artistas (`artists`) e as fotos escolhidas.
            CREATE TABLE IF NOT EXISTS artist_rules (
                name_key TEXT NOT NULL,
                kind TEXT NOT NULL,
                value TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (name_key, kind)
            );
            CREATE TABLE IF NOT EXISTS artist_images (name_key TEXT PRIMARY KEY, image TEXT NOT NULL);
            -- Como estavam as etiquetas antes de cada edição em lote, para desfazer.
            CREATE TABLE IF NOT EXISTS tag_undo (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                batch INTEGER NOT NULL,
                track_id INTEGER NOT NULL,
                tags TEXT NOT NULL,
                cover BLOB
            );
            -- De onde a playlist importada veio, e o que já foi mostrado de lá.
            CREATE TABLE IF NOT EXISTS playlist_sources (
                playlist_id INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
                url TEXT NOT NULL,
                known TEXT NOT NULL DEFAULT '[]',
                checked_at INTEGER NOT NULL DEFAULT 0
            );
            -- Playlists automáticas criadas pela pessoa.
            CREATE TABLE IF NOT EXISTS rule_playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                rules TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT 0
            );
            -- O que o som e o arquivo dizem de cada música (`facts`).
            CREATE TABLE IF NOT EXISTS track_facts (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                bpm REAL NOT NULL DEFAULT 0,
                song_key TEXT NOT NULL DEFAULT '',
                key_by_hand INTEGER NOT NULL DEFAULT 0,
                energy INTEGER NOT NULL DEFAULT 0,
                start_ms INTEGER NOT NULL DEFAULT 0,
                end_ms INTEGER NOT NULL DEFAULT 0,
                cutoff_hz INTEGER NOT NULL DEFAULT 0,
                codec TEXT NOT NULL DEFAULT '',
                kbps INTEGER NOT NULL DEFAULT 0,
                sample_rate INTEGER NOT NULL DEFAULT 0,
                bits INTEGER NOT NULL DEFAULT 0,
                has_cover INTEGER NOT NULL DEFAULT 0,
                file_stamp TEXT NOT NULL DEFAULT '',
                sound_stamp TEXT NOT NULL DEFAULT ''
            );
            -- Letra de cada música, para buscar por trecho. `origin`: 'file' (do
            -- arquivo), 'net' (LRCLIB) ou 'none' (não tem).
            CREATE TABLE IF NOT EXISTS lyrics (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                body TEXT NOT NULL DEFAULT '',
                origin TEXT NOT NULL DEFAULT 'none',
                translation TEXT NOT NULL DEFAULT '',
                asked_at INTEGER NOT NULL DEFAULT 0
            );
            -- Créditos do MusicBrainz.
            CREATE TABLE IF NOT EXISTS credits (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                mbid TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '[]'
            );
            -- Pastas de playlists.
            CREATE TABLE IF NOT EXISTS playlist_folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                closed INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        // Bancos criados antes de existir a opção de fixar.
        if conn.prepare("SELECT pinned_at FROM playlists LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE playlists ADD COLUMN pinned_at INTEGER NOT NULL DEFAULT 0")?;
        }
        if conn.prepare("SELECT folder_id FROM playlists LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE playlists ADD COLUMN folder_id INTEGER NOT NULL DEFAULT 0")?;
        }
        // De qual celular veio a escuta; vazio = deste computador.
        if conn.prepare("SELECT device FROM plays LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE plays ADD COLUMN device TEXT NOT NULL DEFAULT ''")?;
        }
        // Idem para o limite de espaço dos clipes.
        if conn.prepare("SELECT seen_at, keep FROM clips LIMIT 0").is_err() {
            conn.execute_batch(
                "ALTER TABLE clips ADD COLUMN seen_at INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE clips ADD COLUMN keep INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Idem para o que a 2.6 passou a ler dos arquivos. `tags_read` = 0 manda reler.
        if conn.prepare("SELECT tags_read FROM tracks LIMIT 0").is_err() {
            conn.execute_batch(
                "ALTER TABLE tracks ADD COLUMN genre TEXT NOT NULL DEFAULT '';
                 ALTER TABLE tracks ADD COLUMN year INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE tracks ADD COLUMN track_no INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE tracks ADD COLUMN disc_no INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE tracks ADD COLUMN bpm INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE tracks ADD COLUMN album_artist TEXT NOT NULL DEFAULT '';
                 ALTER TABLE tracks ADD COLUMN tags_read INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        Ok(Library { conn })
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    // ------------------------------------------------------------- faixas

    pub fn tracks(&self) -> Vec<Track> {
        let sql = format!("SELECT {TRACK_COLS} FROM tracks ORDER BY added_at DESC, id DESC");
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        stmt.query_map([], track_from)
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.conn
            .query_row("SELECT 1 FROM tracks LIMIT 1", [], |_| Ok(()))
            .optional()
            .is_ok_and(|r| r.is_none())
    }

    /// Inclui um arquivo. Se o caminho já existe devolve a faixa existente, apenas
    /// limpando a marca de "sumiu": o que o usuário editou nela é preservado.
    /// O segundo valor diz se a faixa é nova.
    pub fn add_track(&self, t: &NewTrack) -> rusqlite::Result<(i64, bool)> {
        let known: Option<i64> = self
            .conn
            .query_row("SELECT id FROM tracks WHERE file_path = ?1", [&t.path], |r| r.get(0))
            .optional()?;
        if let Some(id) = known {
            let n = self
                .conn
                .execute("UPDATE tracks SET missing = 0 WHERE id = ?1 AND missing <> 0", [id])?;
            if n > 0 {
                bump();
            }
            return Ok((id, false));
        }
        let (c1, c2) = gradient_for(&format!("{}{}", t.artist, t.title));
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO tracks (title, artist, album, file_path, duration_ms, cover_color1, \
             cover_color2, liked, liked_at, added_at, genre, year, track_no, disc_no, bpm, \
             album_artist, tags_read) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
            params![
                t.title,
                t.artist,
                t.album,
                t.path,
                t.duration_ms,
                c1,
                c2,
                t.liked as i64,
                if t.liked { now } else { 0 },
                now,
                t.extra.genre,
                t.extra.year,
                t.extra.track_no,
                t.extra.disc_no,
                t.extra.bpm,
                t.extra.album_artist,
                t.extra.read as i64
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        bump();
        Ok((id, true))
    }

    pub fn set_liked(&self, id: i64, liked: bool) {
        self.write(
            "UPDATE tracks SET liked = ?1, liked_at = ?2 WHERE id = ?3",
            params![liked as i64, now_ms(), id],
        );
    }

    pub fn update_tags(&self, path: &str, title: &str, artist: &str, album: &str) {
        // O histórico acompanha, para a música não aparecer duas vezes nele.
        self.write(
            "UPDATE plays SET title = ?1, artist = ?2, album = ?3 \
             WHERE track_id IN (SELECT id FROM tracks WHERE file_path = ?4)",
            params![title, artist, album, path],
        );
        self.write(
            "UPDATE tracks SET title = ?1, artist = ?2, album = ?3 WHERE file_path = ?4",
            params![title, artist, album, path],
        );
    }

    /// O que a edição mudou além do nome. O disco fica: a tela não o edita.
    pub fn update_extra(&self, path: &str, x: &Extra) {
        self.write(
            "UPDATE tracks SET genre = ?1, year = ?2, track_no = ?3, bpm = ?4, album_artist = ?5 WHERE file_path = ?6",
            params![x.genre, x.year, x.track_no, x.bpm, x.album_artist, path],
        );
    }

    /// Quanto cada música já tocou, em milissegundos.
    pub fn listened_by_track(&self) -> HashMap<i64, i64> {
        self.conn
            .prepare("SELECT track_id, SUM(listened_ms) FROM plays GROUP BY track_id")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    /// Grava o que foi lido do arquivo. A duração só entra onde faltava, e o nome
    /// não é tocado: a pessoa pode tê-lo mudado só no app.
    pub fn set_extra(&self, id: i64, x: &Extra, duration_ms: i64) {
        let done = self.conn.execute(
            "UPDATE tracks SET genre = ?1, year = ?2, track_no = ?3, disc_no = ?4, bpm = ?5, \
             album_artist = ?6, tags_read = 1, \
             duration_ms = CASE WHEN duration_ms > 0 THEN duration_ms ELSE ?7 END WHERE id = ?8",
            params![x.genre, x.year, x.track_no, x.disc_no, x.bpm, x.album_artist, duration_ms, id],
        );
        if let Err(e) = done {
            crate::applog::error(&format!("etiquetas da faixa {id}: {e}"));
        }
    }

    /// Faixas que ainda precisam ter o arquivo lido.
    pub fn unread_tracks(&self) -> Vec<(i64, String)> {
        self.conn
            .prepare("SELECT id, file_path FROM tracks WHERE missing = 0 AND tags_read = 0")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    pub fn set_path(&self, old: &str, new: &str) {
        self.write("UPDATE OR IGNORE tracks SET file_path = ?1, missing = 0 WHERE file_path = ?2", [new, old]);
    }

    pub fn set_missing(&self, id: i64, missing: bool) {
        self.write("UPDATE tracks SET missing = ?1 WHERE id = ?2", params![missing as i64, id]);
    }

    pub fn mark_played(&self, id: i64) {
        self.write(
            "UPDATE tracks SET play_count = play_count + 1, last_played_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        );
    }

    /// Tira da biblioteca. O arquivo no disco não é tocado.
    pub fn remove_track(&self, id: i64) {
        self.write("DELETE FROM tracks WHERE id = ?1", [id]);
    }

    // ---------------------------------------------------------- playlists

    pub fn playlists(&self) -> Vec<Playlist> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT p.id, p.name, p.cover_color1, p.cover_color2, p.cover_image, p.created_at, p.pinned_at, p.folder_id, \
                    COUNT(t.id), COALESCE(SUM(t.duration_ms), 0) \
             FROM playlists p \
             LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id \
             LEFT JOIN tracks t ON t.id = pt.track_id \
             WHERE p.id <> 0 GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                color1: r.get(2)?,
                color2: r.get(3)?,
                cover_image: r.get(4)?,
                created_at: r.get(5)?,
                pinned_at: r.get(6)?,
                folder: r.get(7)?,
                count: r.get::<_, i64>(8)? as usize,
                duration_ms: r.get(9)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Ids das faixas de cada playlist, na ordem.
    pub fn memberships(&self) -> HashMap<i64, Vec<i64>> {
        let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT playlist_id, track_id FROM playlist_tracks ORDER BY playlist_id, position",
        ) else {
            return out;
        };
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))) {
            for (p, t) in rows.flatten() {
                out.entry(p).or_default().push(t);
            }
        }
        out
    }

    #[cfg(test)]
    pub fn playlist_tracks(&self, id: i64) -> Vec<i64> {
        self.memberships().remove(&id).unwrap_or_default()
    }

    /// Cria a playlist. Nome repetido ganha um número, em vez de falhar.
    pub fn create_playlist(&self, name: &str) -> rusqlite::Result<i64> {
        let name = self.free_name(name, 0);
        let (c1, c2) = gradient_for(&name);
        self.conn.execute(
            "INSERT INTO playlists (name, cover_color1, cover_color2, created_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![name, c1, c2, now_ms()],
        )?;
        let id = self.conn.last_insert_rowid();
        bump();
        Ok(id)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) {
        let name = self.free_name(name, id);
        self.write("UPDATE playlists SET name = ?1 WHERE id = ?2", params![name, id]);
    }

    fn free_name(&self, wanted: &str, own_id: i64) -> String {
        let wanted = match wanted.trim() {
            "" => "Playlist",
            w => w,
        };
        let taken = |name: &str| {
            self.conn
                .query_row(
                    "SELECT 1 FROM playlists WHERE name = ?1 AND id <> ?2",
                    params![name, own_id],
                    |_| Ok(()),
                )
                .is_ok()
        };
        std::iter::once(wanted.to_string())
            .chain((2..).map(|n| format!("{wanted} {n}")))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    pub fn delete_playlist(&self, id: i64) {
        self.write("DELETE FROM playlists WHERE id = ?1", [id]);
    }

    pub fn set_playlist_cover(&self, id: i64, image: &str) {
        self.write("UPDATE playlists SET cover_image = ?1 WHERE id = ?2", params![image, id]);
    }

    // ------------------------------------------------------------- pastas

    pub fn folders(&self) -> Vec<Folder> {
        self.conn
            .prepare("SELECT id, name, closed FROM playlist_folders ORDER BY name COLLATE NOCASE, id")
            .and_then(|mut s| {
                let row = |r: &Row| Ok(Folder { id: r.get(0)?, name: r.get(1)?, closed: r.get::<_, i64>(2)? != 0 });
                s.query_map([], row).map(|r| r.flatten().collect())
            })
            .unwrap_or_default()
    }

    pub fn create_folder(&self, name: &str) -> i64 {
        self.write("INSERT INTO playlist_folders (name) VALUES (?1)", [name.trim()]);
        self.conn.last_insert_rowid()
    }

    pub fn rename_folder(&self, id: i64, name: &str) {
        self.write("UPDATE playlist_folders SET name = ?1 WHERE id = ?2", params![name.trim(), id]);
    }

    pub fn close_folder(&self, id: i64, closed: bool) {
        self.write("UPDATE playlist_folders SET closed = ?1 WHERE id = ?2", params![closed as i64, id]);
    }

    /// Só a pasta some: as playlists voltam a ficar soltas.
    pub fn delete_folder(&self, id: i64) {
        self.write("UPDATE playlists SET folder_id = 0 WHERE folder_id = ?1", [id]);
        self.write("DELETE FROM playlist_folders WHERE id = ?1", [id]);
    }

    pub fn move_to_folder(&self, playlist: i64, folder: i64) {
        self.write("UPDATE playlists SET folder_id = ?1 WHERE id = ?2", [folder, playlist]);
    }

    pub fn pin_playlist(&self, id: i64, pinned: bool) {
        let at = if pinned { now_ms() } else { 0 };
        self.write("UPDATE playlists SET pinned_at = ?1 WHERE id = ?2", [at, id]);
    }

    /// Acrescenta no fim; faixas já presentes ficam onde estão. Devolve quantas
    /// entraram.
    pub fn add_to_playlist(&self, playlist: i64, tracks: &[i64]) -> usize {
        let last: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position), 0) FROM playlist_tracks WHERE playlist_id = ?1",
                [playlist],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let mut added = 0;
        for track in tracks {
            let pos = last + (added as i64 + 1) * GAP;
            added += self
                .conn
                .execute(
                    "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) \
                     VALUES (?1, ?2, ?3, ?4)",
                    params![playlist, track, pos, now_ms()],
                )
                .unwrap_or(0);
        }
        bump();
        added
    }

    pub fn remove_from_playlist(&self, playlist: i64, track: i64) {
        self.write(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
            [playlist, track],
        );
    }

    /// Grava uma ordem nova para as faixas que já estão na playlist.
    pub fn reorder_playlist(&self, playlist: i64, order: &[i64]) {
        let Ok(tx) = self.conn.unchecked_transaction() else {
            return;
        };
        for (i, track) in order.iter().enumerate() {
            tx.execute(
                "UPDATE playlist_tracks SET position = ?1 WHERE playlist_id = ?2 AND track_id = ?3",
                params![(i as i64 + 1) * GAP, playlist, track],
            )
            .ok();
        }
        tx.commit().ok();
        bump();
    }

    // ------------------------------------------- importações em andamento

    /// `title`/`artist` são os da lista original: o vídeo do YouTube costuma vir com
    /// título do tipo "Banda - Música (Clipe Oficial)".
    pub fn want(&self, url: &str, playlist: i64, position: i64, title: &str, artist: &str) {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO playlist_wants (url, playlist_id, position, title, artist) \
                 VALUES (?1,?2,?3,?4,?5)",
                params![url, playlist, position, title, artist],
            )
            .ok();
    }

    /// De onde a playlist veio e o que já foi mostrado de lá.
    pub fn playlist_source(&self, playlist: i64) -> Option<(String, Vec<String>)> {
        let row = self.conn.query_row("SELECT url, known FROM playlist_sources WHERE playlist_id = ?1", [playlist], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        });
        row.ok().map(|(url, known)| (url, serde_json::from_str(&known).unwrap_or_default()))
    }

    /// Playlists que acompanham um link.
    pub fn playlist_links(&self) -> HashMap<i64, String> {
        self.conn
            .prepare("SELECT playlist_id, url FROM playlist_sources")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    pub fn set_playlist_source(&self, playlist: i64, url: &str, known: &[String]) {
        self.write(
            "INSERT OR REPLACE INTO playlist_sources (playlist_id, url, known, checked_at) VALUES (?1, ?2, ?3, ?4)",
            params![playlist, url, serde_json::to_string(known).unwrap_or_default(), now_ms()],
        );
    }

    pub fn last_position(&self, playlist: i64) -> i64 {
        self.conn
            .query_row(
                "SELECT MAX(COALESCE((SELECT MAX(position) FROM playlist_tracks WHERE playlist_id = ?1), 0), \
                            COALESCE((SELECT MAX(position) FROM playlist_wants WHERE playlist_id = ?1), 0))",
                [playlist],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    pub fn is_wanted(&self, url: &str) -> bool {
        self.conn
            .query_row("SELECT 1 FROM playlist_wants WHERE url = ?1 LIMIT 1", [url], |_| Ok(()))
            .is_ok()
    }

    /// A faixa baixada de `url` chegou: coloca nas playlists que a esperavam, na
    /// posição da lista original (os downloads terminam fora de ordem).
    pub fn fulfil(&self, url: &str, track: i64) {
        let wants: Vec<(i64, i64, String, String)> = self
            .conn
            .prepare("SELECT playlist_id, position, title, artist FROM playlist_wants WHERE url = ?1")
            .and_then(|mut s| {
                s.query_map([url], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map(|r| r.flatten().collect())
            })
            .unwrap_or_default();
        if wants.is_empty() {
            return;
        }
        for (playlist, position, title, artist) in wants {
            if !title.is_empty() {
                self.write(
                    "UPDATE tracks SET title = ?1, artist = ?2 WHERE id = ?3",
                    params![title, artist, track],
                );
            }
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) \
                     VALUES (?1, ?2, ?3, ?4)",
                    params![playlist, track, position, now_ms()],
                )
                .ok();
        }
        self.write("DELETE FROM playlist_wants WHERE url = ?1", [url]);
    }

    // -------------------------------------------------------- reprodução

    pub fn load_playback(&self) -> SavedPlayback {
        self.conn
            .query_row(
                "SELECT current_track_id, position_ms, volume, muted, shuffle, repeat_mode, \
                 context_ids, context_index, context_name, user_queue_ids \
                 FROM playback_state WHERE id = 1",
                [],
                |r| {
                    let track: i64 = r.get(0)?;
                    Ok(SavedPlayback {
                        track: (track != 0).then_some(track),
                        position_ms: r.get(1)?,
                        volume: r.get::<_, f64>(2)? as f32,
                        muted: r.get::<_, i64>(3)? != 0,
                        shuffle: r.get::<_, i64>(4)? != 0,
                        repeat: r.get::<_, i64>(5)?.clamp(0, 2) as u8,
                        context: parse_ids(&r.get::<_, String>(6)?),
                        context_index: r.get(7)?,
                        context_name: r.get(8)?,
                        user_queue: parse_ids(&r.get::<_, String>(9)?),
                    })
                },
            )
            .unwrap_or(SavedPlayback { volume: 0.8, context_index: -1, ..Default::default() })
    }

    // --------------------------------------------------- desfazer em lote

    /// Guarda como a música estava antes de uma edição em lote. `cover` só quando a
    /// capa também muda. Ficam as cinco últimas edições.
    pub fn save_undo(&self, batch: i64, track: i64, tags: &str, cover: Option<&[u8]>) -> bool {
        self.conn.execute("DELETE FROM tag_undo WHERE batch NOT IN \
             (SELECT DISTINCT batch FROM tag_undo WHERE batch <> ?1 ORDER BY batch DESC LIMIT 4) AND batch <> ?1", [batch]).ok();
        self.conn
            .execute("INSERT INTO tag_undo (batch, track_id, tags, cover) VALUES (?1, ?2, ?3, ?4)", params![batch, track, tags, cover])
            .is_ok()
    }

    /// A última edição em lote: o número dela e quantas músicas mudou.
    pub fn last_undo(&self) -> Option<(i64, usize)> {
        self.conn
            .query_row("SELECT batch, COUNT(*) FROM tag_undo GROUP BY batch ORDER BY batch DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as usize))
            })
            .ok()
    }

    pub fn undo_items(&self, batch: i64) -> Vec<(i64, String, Option<Vec<u8>>)> {
        self.conn
            .prepare("SELECT track_id, tags, cover FROM tag_undo WHERE batch = ?1 ORDER BY id")
            .and_then(|mut s| s.query_map([batch], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    pub fn drop_undo(&self, batch: i64) {
        self.conn.execute("DELETE FROM tag_undo WHERE batch = ?1", [batch]).ok();
    }

    pub fn save_playback(&self, s: &SavedPlayback) {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO playback_state (id, current_track_id, position_ms, volume, \
                 muted, shuffle, repeat_mode, context_ids, context_index, context_name, \
                 user_queue_ids) VALUES (1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    s.track.unwrap_or(0),
                    s.position_ms,
                    s.volume as f64,
                    s.muted as i64,
                    s.shuffle as i64,
                    s.repeat as i64,
                    join_ids(&s.context),
                    s.context_index,
                    s.context_name,
                    join_ids(&s.user_queue)
                ],
            )
            .ok();
    }

    // ----------------------------------------------- metadados e celulares

    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |r| r.get(0))
            .ok()
    }

    pub fn set_meta(&self, key: &str, value: &str) {
        self.conn
            .execute(
                "INSERT INTO sync_meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .ok();
    }

    pub fn devices(&self) -> Vec<Device> {
        self.conn
            .prepare("SELECT device_id, name, last_sync_at FROM sync_devices ORDER BY created_at")
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok(Device { id: r.get(0)?, name: r.get(1)?, last_sync_at: r.get(2)? })
                })
                .map(|r| r.flatten().collect())
            })
            .unwrap_or_default()
    }

    pub fn revoke_device(&self, id: &str) {
        self.write("DELETE FROM sync_devices WHERE device_id = ?1", [id]);
    }

    // ------------------------------------------------------------- clipes

    pub fn clips(&self) -> HashMap<i64, Clip> {
        let sql = "SELECT track_id, file_path, duration_ms, fps_num, fps_den FROM clips WHERE fps_num > 0 AND fps_den > 0";
        let Ok(mut stmt) = self.conn.prepare(sql) else { return HashMap::new() };
        stmt.query_map([], |r| {
            let clip = Clip {
                path: r.get::<_, String>(1)?.into(),
                duration_ms: r.get::<_, i64>(2)?.max(0) as u64,
                fps: (r.get(3)?, r.get(4)?),
            };
            Ok((r.get(0)?, clip))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    pub fn set_clip(&self, track: i64, c: &Clip) {
        self.write(
            "INSERT OR REPLACE INTO clips (track_id, file_path, duration_ms, fps_num, fps_den, seen_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![track, c.path.to_string_lossy(), c.duration_ms as i64, c.fps.0, c.fps.1, now_ms()],
        );
    }

    /// Não mexe em `epoch`: nenhuma tela mostra isto.
    pub fn clip_seen(&self, track: i64) {
        self.conn.execute("UPDATE clips SET seen_at = ?1 WHERE track_id = ?2", [now_ms(), track]).ok();
    }

    pub fn keep_clip(&self, track: i64, keep: bool) {
        self.write("UPDATE clips SET keep = ?1 WHERE track_id = ?2", [keep as i64, track]);
    }

    /// Música, arquivo, última vez visto e se é para manter.
    pub fn clip_uses(&self) -> Vec<(i64, std::path::PathBuf, i64, bool)> {
        let Ok(mut stmt) = self.conn.prepare("SELECT track_id, file_path, seen_at, keep FROM clips") else {
            return Vec::new();
        };
        stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?.into(), r.get(2)?, r.get::<_, i64>(3)? != 0)))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn remove_clip(&self, track: i64) {
        self.write("DELETE FROM clips WHERE track_id = ?1", [track]);
    }

    pub(super) fn write(&self, sql: &str, p: impl rusqlite::Params) {
        if let Err(e) = self.conn.execute(sql, p) {
            crate::applog::error(&format!("biblioteca: {e}"));
        }
        bump();
    }
}

/// Par de cores estável para quem não tem capa.
pub fn gradient_for(key: &str) -> (&'static str, &'static str) {
    let h = key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    GRADIENTS[h as usize % GRADIENTS.len()]
}

pub fn parse_ids(csv: &str) -> Vec<i64> {
    csv.split(',').filter_map(|s| s.trim().parse().ok()).collect()
}

pub fn join_ids(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(lib: &Library, name: &str) -> i64 {
        let t = NewTrack { title: name.into(), path: format!("C:/m/{name}.mp3"), ..Default::default() };
        lib.add_track(&t).unwrap().0
    }

    #[test]
    fn same_file_is_not_added_twice_and_edits_survive() {
        let lib = Library::in_memory();
        assert!(lib.is_empty());
        let id = add(&lib, "a");
        lib.update_tags("C:/m/a.mp3", "Novo título", "Artista", "");
        lib.set_missing(id, true);
        let again = NewTrack { title: "a".into(), path: "C:/m/a.mp3".into(), ..Default::default() };
        assert_eq!(lib.add_track(&again).unwrap(), (id, false));
        let t = &lib.tracks()[0];
        assert_eq!((t.title.as_str(), t.missing), ("Novo título", false));
        assert!(!lib.is_empty());
    }

    #[test]
    fn playlist_keeps_order_dedupes_and_reorders() {
        let lib = Library::in_memory();
        let ids: Vec<i64> = ["a", "b", "c"].iter().map(|n| add(&lib, n)).collect();
        let p = lib.create_playlist("Rock").unwrap();
        assert_eq!(lib.add_to_playlist(p, &ids), 3);
        assert_eq!(lib.add_to_playlist(p, &ids[..1]), 0, "repetida não entra");
        assert_eq!(lib.playlist_tracks(p), ids);
        lib.reorder_playlist(p, &[ids[2], ids[0], ids[1]]);
        assert_eq!(lib.playlist_tracks(p), [ids[2], ids[0], ids[1]]);
        lib.remove_track(ids[0]);
        assert_eq!(lib.playlist_tracks(p), [ids[2], ids[1]], "sai junto com a faixa");
        assert_eq!(lib.playlists()[0].count, 2);
    }

    #[test]
    fn pinning_works_on_databases_from_before_it_existed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velho.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
                    cover_color1 TEXT NOT NULL DEFAULT '', cover_color2 TEXT NOT NULL DEFAULT '',
                    cover_image TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO playlists (name) VALUES ('Antiga');",
            )
            .unwrap();
        for _ in 0..2 {
            let lib = Library::open(&path).unwrap();
            assert_eq!(lib.playlists()[0].pinned_at, 0);
        }
        let lib = Library::open(&path).unwrap();
        let id = lib.playlists()[0].id;
        lib.pin_playlist(id, true);
        assert!(lib.playlists()[0].pinned_at > 0);
        lib.pin_playlist(id, false);
        assert_eq!(lib.playlists()[0].pinned_at, 0);
    }

    #[test]
    fn duplicate_playlist_names_get_a_number() {
        let lib = Library::in_memory();
        let a = lib.create_playlist("Mix").unwrap();
        lib.create_playlist("Mix").unwrap();
        lib.create_playlist("  ").unwrap();
        let names: Vec<String> = lib.playlists().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Mix", "Mix 2", "Playlist"]);
        lib.rename_playlist(a, "Mix");
        assert_eq!(lib.playlists()[0].name, "Mix", "renomear para o próprio nome não numera");
    }

    #[test]
    fn imported_downloads_land_in_the_original_order() {
        let lib = Library::in_memory();
        let p = lib.create_playlist("Importada").unwrap();
        lib.want("u1", p, 1024, "", "");
        lib.want("u2", p, 2048, "", "");
        let (b, a) = (add(&lib, "b"), add(&lib, "a"));
        lib.fulfil("u2", b);
        lib.fulfil("u1", a);
        lib.fulfil("outra", a);
        assert_eq!(lib.playlist_tracks(p), [a, b]);
    }

    #[test]
    fn playback_state_roundtrip_and_default() {
        let lib = Library::in_memory();
        assert_eq!(lib.load_playback().volume, 0.8);
        let s = SavedPlayback {
            track: Some(7),
            position_ms: 1234,
            volume: 0.5,
            muted: true,
            shuffle: true,
            repeat: 2,
            context: vec![7, 8, 9],
            context_index: 0,
            context_name: "Curtidas".into(),
            user_queue: vec![3],
        };
        lib.save_playback(&s);
        assert_eq!(lib.load_playback(), s);
    }

    #[test]
    fn clips_survive_and_leave_with_the_track() {
        let lib = Library::in_memory();
        let id = add(&lib, "x");
        let c = Clip::fake("/clipes/é.mp4", 1234);
        lib.set_clip(id, &c);
        assert_eq!(lib.clips().get(&id), Some(&c));
        lib.keep_clip(id, true);
        let uses = lib.clip_uses();
        assert!(uses[0].2 > 0 && uses[0].3, "{uses:?}");
        lib.remove_track(id);
        assert!(lib.clips().is_empty());
    }

    #[test]
    fn clips_from_before_the_space_limit_gain_the_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clips (track_id INTEGER PRIMARY KEY, file_path TEXT NOT NULL, duration_ms INTEGER NOT NULL,
                fps_num INTEGER NOT NULL, fps_den INTEGER NOT NULL);
             INSERT INTO clips VALUES (7, '/a.mp4', 1000, 25, 1);",
        )
        .unwrap();
        let lib = Library::init(conn).unwrap();
        assert_eq!(lib.clip_uses(), [(7, "/a.mp4".into(), 0, false)]);
        assert_eq!(lib.clips().len(), 1);
    }

    #[test]
    fn writes_bump_the_epoch() {
        let lib = Library::in_memory();
        let id = add(&lib, "x");
        let before = epoch();
        lib.set_liked(id, true);
        assert!(epoch() > before);
        assert!(lib.tracks()[0].liked);
    }
}
