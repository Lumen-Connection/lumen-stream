//! Backup e restauração dos dados do app, num `.zip`: biblioteca, playlists,
//! curtidas, histórico, ajustes, temas e capas guardadas pelo app. As músicas em
//! si não entram, e a tela diz isso.
//!
//! O banco está aberto em várias threads, então a restauração não troca nada com o
//! app no ar: ela confere o arquivo, deixa tudo pronto numa pasta e a troca acontece
//! na próxima abertura, antes de qualquer coisa ler os dados. O que havia vai para
//! outra pasta, para dar para voltar atrás.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const FORMAT: u32 = 1;
const PENDING: &str = "restaurar";
const BEFORE: &str = "antes-da-restauracao";
/// Pastas do app que vão inteiras.
const DIRS: [&str; 3] = ["skins", "covers", "images"];
/// Um backup de verdade tem poucos MB; isto só barra um zip feito para encher o disco.
const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
    pub created_at: i64,
    pub tracks: i64,
    pub playlists: i64,
    pub plays: i64,
    /// Imagens fora das pastas do app (capas de playlist): caminho original → nome no zip.
    #[serde(default)]
    pub images: HashMap<String, String>,
}

/// Os avisos daqui em inglês, para a tela.
const ENGLISH: [(&str, &str); 7] = [
    ("não é um backup do Volumen", "this isn't a Volumen backup"),
    ("foi feito numa versão mais nova", "it was made by a newer version"),
    ("backup grande demais", "the backup is too big"),
    ("o backup está sem a biblioteca", "the backup has no library in it"),
    ("a biblioteca do backup está danificada", "the library in the backup is damaged"),
    ("os ajustes do backup estão danificados", "the settings in the backup are damaged"),
    ("o arquivo não abriu como zip", "the file didn't open as a zip"),
];

pub fn explain(error: &str, pt: bool) -> String {
    let known = ENGLISH.iter().find(|(a, _)| !pt && error.starts_with(a));
    known.map_or_else(|| error.to_string(), |(a, b)| error.replacen(a, b, 1))
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Grava o backup em `dest`. Só aparece com esse nome quando está completo.
pub fn create(data: &Path, dest: &Path) -> Result<Manifest, String> {
    let work = tempfile::tempdir().map_err(text)?;
    let copy = work.path().join("lumen.db");
    let live = Connection::open(data.join("lumen.db")).map_err(text)?;
    live.busy_timeout(Duration::from_secs(10)).map_err(text)?;
    // Cópia coerente mesmo com o app gravando.
    live.execute("VACUUM INTO ?1", [copy.to_string_lossy()]).map_err(text)?;
    drop(live);

    let db = Connection::open(&copy).map_err(text)?;
    // As chaves dos celulares ficam no computador: quem abrir o backup não as recebe.
    db.execute_batch("PRAGMA secure_delete = ON; DELETE FROM sync_devices; VACUUM;").map_err(text)?;
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    let mut m = Manifest {
        format: FORMAT,
        version: env!("CARGO_PKG_VERSION").into(),
        created_at: chrono::Utc::now().timestamp(),
        tracks: count("SELECT COUNT(*) FROM tracks"),
        playlists: count("SELECT COUNT(*) FROM playlists WHERE id <> 0"),
        plays: count("SELECT COALESCE(SUM(plays), 0) FROM plays"),
        images: HashMap::new(),
    };
    for path in outside_images(&db, data) {
        let ext = Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or("img").to_lowercase();
        let name = format!("{}.{ext}", m.images.len());
        m.images.insert(path, name);
    }
    drop(db);

    let part = dest.with_extension("zip.part");
    let written = (|| {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&part)?);
        let opts = zip::write::SimpleFileOptions::default();
        let mut put = |name: &str, from: &Path| -> std::io::Result<()> {
            zip.start_file(name, opts)?;
            std::io::copy(&mut std::fs::File::open(from)?, &mut zip)?;
            Ok(())
        };
        put("lumen.db", &copy)?;
        if data.join("config.json").is_file() {
            put("config.json", &data.join("config.json"))?;
        }
        for dir in DIRS {
            for e in std::fs::read_dir(data.join(dir)).into_iter().flatten().flatten() {
                if e.path().is_file() {
                    put(&format!("{dir}/{}", e.file_name().to_string_lossy()), &e.path())?;
                }
            }
        }
        for (from, name) in &m.images {
            put(&format!("fora/{name}"), Path::new(from))?;
        }
        zip.start_file("volumen.json", opts)?;
        zip.write_all(&serde_json::to_vec_pretty(&m)?)?;
        zip.finish()?.sync_all()
    })();
    if let Err(e) = written.and_then(|()| std::fs::rename(&part, dest)) {
        std::fs::remove_file(&part).ok();
        return Err(text(e));
    }
    Ok(m)
}

fn outside_images(db: &Connection, data: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sql in ["SELECT cover_image FROM playlists WHERE cover_image <> ''", "SELECT image FROM artist_images"] {
        if let Ok(mut s) = db.prepare(sql) {
            if let Ok(rows) = s.query_map([], |r| r.get(0)) {
                out.extend(rows.flatten());
            }
        }
    }
    out.retain(|p| Path::new(p).is_file() && !Path::new(p).starts_with(data));
    out.sort();
    out.dedup();
    out
}

/// Lê o resumo, sem restaurar nada.
pub fn inspect(file: &Path) -> Result<Manifest, String> {
    let mut zip = open(file)?;
    let mut s = String::new();
    zip.by_name("volumen.json")
        .map_err(|_| "não é um backup do Volumen".to_string())?
        .take(1024 * 1024)
        .read_to_string(&mut s)
        .map_err(text)?;
    let m: Manifest = serde_json::from_str(&s).map_err(text)?;
    if m.format > FORMAT {
        return Err(format!("foi feito numa versão mais nova ({})", m.version));
    }
    Ok(m)
}

fn open(file: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    zip::ZipArchive::new(std::fs::File::open(file).map_err(text)?)
        .map_err(|_| "o arquivo não abriu como zip".to_string())
}

/// Confere e deixa pronto para a próxima abertura.
pub fn stage(data: &Path, file: &Path) -> Result<Manifest, String> {
    let m = inspect(file)?;
    let pending = data.join(PENDING);
    let half = data.join(format!("{PENDING}.parte"));
    std::fs::remove_dir_all(&half).ok();
    let done = unpack(file, &half).and_then(|()| settle(data, &half, &m)).and_then(|()| {
        std::fs::remove_dir_all(&pending).ok();
        std::fs::rename(&half, &pending).map_err(text)
    });
    if done.is_err() {
        std::fs::remove_dir_all(&half).ok();
    }
    done.map(|()| m)
}

fn unpack(file: &Path, to: &Path) -> Result<(), String> {
    let mut zip = open(file)?;
    std::fs::create_dir_all(to).map_err(text)?;
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(text)?;
        let name = f.name().map_err(text)?.to_string();
        // Só o que este módulo grava, e sempre direto na pasta certa.
        let known = match name.split_once('/') {
            None => matches!(name.as_str(), "lumen.db" | "config.json"),
            Some((dir, n)) => {
                (DIRS.contains(&dir) || dir == "fora") && !n.is_empty() && n != ".." && !n.contains(['/', '\\', ':'])
            }
        };
        if !known {
            continue;
        }
        let dest = to.join(&name);
        dest.parent().map(std::fs::create_dir_all);
        let mut out = std::fs::File::create(&dest).map_err(text)?;
        let n = std::io::copy(&mut (&mut f).take(left + 1), &mut out).map_err(text)?;
        left = left.checked_sub(n).ok_or("backup grande demais")?;
    }
    Ok(())
}

/// Confere o banco e acerta o que depende deste computador.
fn settle(data: &Path, half: &Path, m: &Manifest) -> Result<(), String> {
    let db_file = half.join("lumen.db");
    if !db_file.is_file() {
        return Err("o backup está sem a biblioteca".into());
    }
    let db = Connection::open(&db_file).map_err(text)?;
    let ok: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(text)?;
    let usable = ok == "ok" && db.prepare("SELECT id, file_path FROM tracks LIMIT 0").is_ok();
    if !usable {
        return Err("a biblioteca do backup está danificada".into());
    }
    if let Ok(s) = std::fs::read(half.join("config.json")) {
        serde_json::from_slice::<serde_json::Value>(&s).map_err(|_| "os ajustes do backup estão danificados")?;
    }
    // Capa que estava fora da pasta do app e não existe aqui passa a morar nela.
    for (path, name) in &m.images {
        let from = half.join("fora").join(name);
        if name.contains(['/', '\\', ':']) || Path::new(path).is_file() || !from.is_file() {
            continue;
        }
        let kept = format!("{}-{name}", m.created_at);
        std::fs::create_dir_all(half.join("images")).map_err(text)?;
        std::fs::copy(&from, half.join("images").join(&kept)).map_err(text)?;
        let now = data.join("images").join(&kept).to_string_lossy().into_owned();
        db.execute("UPDATE playlists SET cover_image = ?1 WHERE cover_image = ?2", [&now, path]).map_err(text)?;
        db.execute("UPDATE artist_images SET image = ?1 WHERE image = ?2", [&now, path]).ok();
    }
    std::fs::remove_dir_all(half.join("fora")).ok();
    // Mesma biblioteca de antes: os celulares pareados hoje continuam valendo.
    db.execute("ATTACH ?1 AS hoje", [data.join("lumen.db").to_string_lossy()]).map_err(text)?;
    db.execute_batch(
        "INSERT OR IGNORE INTO sync_devices (device_id, name, token_hash, created_at, last_sync_at)
         SELECT device_id, name, token_hash, created_at, last_sync_at FROM hoje.sync_devices
         WHERE (SELECT value FROM hoje.sync_meta WHERE key = 'server_id')
             = (SELECT value FROM main.sync_meta WHERE key = 'server_id');
         DETACH hoje;",
    )
    .map_err(text)?;
    Ok(())
}

/// Troca os dados pelos que `stage` deixou prontos. Chamada na abertura, antes de
/// tudo. `Some(Ok)` = restaurou agora.
pub fn apply_pending(data: &Path) -> Option<Result<(), String>> {
    let pending = data.join(PENDING);
    if !pending.join("lumen.db").is_file() {
        return None;
    }
    // O app que pediu a restauração pode ainda estar fechando.
    let start = Instant::now();
    loop {
        match swap(data, &pending) {
            Err(_) if start.elapsed() < Duration::from_secs(12) => std::thread::sleep(Duration::from_millis(300)),
            r => return Some(r),
        }
    }
}

fn swap(data: &Path, pending: &Path) -> Result<(), String> {
    let before = data.join(BEFORE);
    std::fs::remove_dir_all(&before).ok();
    std::fs::create_dir_all(&before).map_err(text)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| {
        for name in ["lumen.db", "lumen.db-wal", "lumen.db-shm", "lumen.db-journal", "config.json", "skins", "covers", "images"] {
            let (now, new) = (data.join(name), pending.join(name));
            // Pasta ou ajuste que o backup não tem fica como está.
            if now.exists() && (new.exists() || name.starts_with("lumen.db")) {
                std::fs::rename(&now, before.join(name))?;
                moved.push((before.join(name), now.clone()));
            }
            if new.exists() {
                std::fs::rename(&new, &now)?;
                moved.push((now, new));
            }
        }
        Ok::<(), std::io::Error>(())
    })();
    if let Err(e) = result {
        for (at, back) in moved.into_iter().rev() {
            std::fs::rename(at, back).ok();
        }
        return Err(text(e));
    }
    std::fs::remove_dir_all(pending).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::{Library, NewTrack};

    fn data(name: &str) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        std::fs::create_dir(&p).unwrap();
        (d, p)
    }

    fn song(lib: &Library, n: &str) -> i64 {
        lib.add_track(&NewTrack { title: n.into(), path: format!("/m/{n}"), ..Default::default() }).unwrap().0
    }

    #[test]
    fn a_backup_brings_everything_back_and_leaves_the_phones_out() {
        let (_a, old) = data("a");
        let outside = tempfile::tempdir().unwrap();
        let picture = outside.path().join("capa.png");
        std::fs::write(&picture, "imagem").unwrap();
        {
            let lib = Library::open(&old.join("lumen.db")).unwrap();
            let id = song(&lib, "Uma");
            lib.set_liked(id, true);
            let p = lib.create_playlist("Viagem").unwrap();
            lib.add_to_playlist(p, &[id]);
            lib.set_playlist_cover(p, &picture.to_string_lossy());
            lib.conn.execute("INSERT INTO sync_devices (device_id, token_hash) VALUES ('cel', 'segredo')", []).unwrap();
        }
        std::fs::write(old.join("config.json"), "{\"lang\":\"Pt\"}").unwrap();
        std::fs::create_dir(old.join("skins")).unwrap();
        std::fs::write(old.join("skins/x-bg.png"), "arte").unwrap();
        let file = outside.path().join("b.zip");
        let m = create(&old, &file).unwrap();
        assert_eq!((m.tracks, m.playlists), (1, 1));
        assert_eq!(inspect(&file).unwrap(), m);
        std::fs::remove_file(&picture).unwrap();

        // Outro computador, com outra biblioteca.
        let (_b, new) = data("b");
        song(&Library::open(&new.join("lumen.db")).unwrap(), "Outra");
        stage(&new, &file).unwrap();
        assert_eq!(Library::open(&new.join("lumen.db")).unwrap().tracks()[0].title, "Outra", "nada muda antes de reabrir");
        assert_eq!(apply_pending(&new), Some(Ok(())));
        let lib = Library::open(&new.join("lumen.db")).unwrap();
        let t = &lib.tracks()[0];
        assert_eq!((t.title.as_str(), t.liked), ("Uma", true));
        let cover = lib.playlists()[0].cover_image.clone();
        assert!(Path::new(&cover).starts_with(&new) && std::fs::read_to_string(&cover).unwrap() == "imagem");
        assert!(lib.devices().is_empty(), "as chaves dos celulares não viajam");
        assert_eq!(std::fs::read_to_string(new.join("skins/x-bg.png")).unwrap(), "arte");
        assert!(new.join(BEFORE).join("lumen.db").is_file(), "o que havia continua guardado");
        assert_eq!(apply_pending(&new), None, "só uma vez");
    }

    #[test]
    fn the_same_computer_keeps_its_phones() {
        let (_a, d) = data("a");
        let lib = Library::open(&d.join("lumen.db")).unwrap();
        lib.set_meta("server_id", "eu");
        lib.conn.execute("INSERT INTO sync_devices (device_id, token_hash) VALUES ('cel', 'x')", []).unwrap();
        drop(lib);
        let file = d.join("b.zip");
        create(&d, &file).unwrap();
        stage(&d, &file).unwrap();
        assert_eq!(apply_pending(&d), Some(Ok(())));
        assert_eq!(Library::open(&d.join("lumen.db")).unwrap().devices().len(), 1);
    }

    #[test]
    fn bad_files_change_nothing() {
        let (_a, d) = data("a");
        song(&Library::open(&d.join("lumen.db")).unwrap(), "Minha");
        let bad = d.join("ruim.zip");
        std::fs::write(&bad, "isto não é zip").unwrap();
        assert!(stage(&d, &bad).is_err());
        let make = |entries: &[(&str, &[u8])]| {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
            for (n, b) in entries {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b).unwrap();
            }
            z.finish().unwrap();
        };
        make(&[("volumen.json", b"{\"format\":99,\"version\":\"9.0\",\"created_at\":0,\"tracks\":0,\"playlists\":0,\"plays\":0}")]);
        assert!(stage(&d, &bad).unwrap_err().contains("9.0"));
        let ok = b"{\"format\":1,\"version\":\"2.6.0\",\"created_at\":0,\"tracks\":0,\"playlists\":0,\"plays\":0}";
        make(&[("volumen.json", ok), ("lumen.db", b"lixo"), ("../fora.txt", b"x"), ("skins/../../fora.txt", b"x")]);
        assert!(stage(&d, &bad).is_err());
        assert!(!d.parent().unwrap().join("fora.txt").exists() && !d.join("fora.txt").exists());
        assert_eq!(apply_pending(&d), None);
        assert_eq!(Library::open(&d.join("lumen.db")).unwrap().tracks().len(), 1);
    }
}
