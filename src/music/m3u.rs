//! Playlists em `.m3u8`: exportar para outros programas e trazer de volta.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::library::{Library, Track};
use super::{artists, scan};

pub fn write<'a>(tracks: impl Iterator<Item = &'a Track>) -> String {
    let mut s = String::from("#EXTM3U\n");
    for t in tracks {
        let one = |x: &str| x.replace(['\r', '\n'], " ");
        let name = if t.artist.is_empty() { one(&t.title) } else { format!("{} - {}", one(&t.artist), one(&t.title)) };
        let secs = if t.duration_ms > 0 { t.duration_ms / 1000 } else { -1 };
        s.push_str(&format!("#EXTINF:{secs},{name}\n{}\n", t.path));
    }
    s
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// "Artista - Título", quando o arquivo diz.
    pub label: String,
}

/// `.m3u8` é UTF-8; `.m3u` antigo costuma vir na página de código do Windows.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    }
}

pub fn parse(bytes: &[u8], folder: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut label = String::new();
    for line in decode(bytes).lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            label = info.split_once(',').map_or("", |x| x.1).trim().to_string();
        } else if !line.starts_with('#') {
            let raw = match line.strip_prefix("file:///") {
                Some(p) => unescape(p),
                None => line.to_string(),
            };
            let label = std::mem::take(&mut label);
            // Rádios e links não são arquivos.
            if !raw.contains("://") {
                out.push(Entry { path: folder.join(raw.replace('\\', std::path::MAIN_SEPARATOR_STR)), label });
            }
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Cria a playlist. Quem não está na biblioteca entra, se o arquivo existir; se
/// não, vale a música de mesmo nome. Devolve o id, quantas entraram e quantas não.
pub fn import(lib: &Library, file: &Path) -> Result<(i64, usize, usize), String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let entries = parse(&bytes, file.parent().unwrap_or(Path::new("")));
    let tracks = lib.tracks();
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let by_path: HashMap<String, i64> = tracks.iter().map(|t| (norm(&t.path), t.id)).collect();
    let name = |artist: &str, title: &str| artists::key(&format!("{artist} {title}"));
    let by_name: HashMap<String, i64> = tracks.iter().map(|t| (name(&t.artist, &t.title), t.id)).collect();
    let mut ids = Vec::new();
    let mut lost = 0;
    for e in &entries {
        let known = by_path.get(&norm(&e.path.to_string_lossy())).copied();
        let added = || {
            let real = scan::is_audio(&e.path) && e.path.is_file();
            real.then(|| lib.add_track(&scan::read(&e.path)).ok()).flatten().map(|x| x.0)
        };
        match known.or_else(added).or_else(|| by_name.get(&artists::key(&e.label)).copied()) {
            Some(id) => ids.push(id),
            None => lost += 1,
        }
    }
    if ids.is_empty() {
        return Err(String::new());
    }
    let id = lib
        .create_playlist(&file.file_stem().unwrap_or_default().to_string_lossy())
        .map_err(|e| e.to_string())?;
    let n = lib.add_to_playlist(id, &ids);
    Ok((id, n, lost))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    #[test]
    fn what_goes_out_comes_back() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::in_memory();
        let add = |title: &str, path: String| {
            let t = NewTrack { title: title.into(), artist: "Banda".into(), path, duration_ms: 61_000, ..Default::default() };
            lib.add_track(&t).unwrap().0
        };
        let a = add("Ação", d.path().join("a.mp3").to_string_lossy().into_owned());
        let b = add("Outra", "/longe/b.mp3".into());
        let list = write(lib.tracks().iter().rev());
        assert!(list.starts_with("#EXTM3U\n#EXTINF:61,Banda - Ação\n"));
        // Num arquivo novo dentro da pasta, e outro que só bate pelo nome.
        std::fs::write(d.path().join("nova.mp3"), "x").unwrap();
        let file = d.path().join("Minha lista.m3u8");
        std::fs::write(&file, format!("\u{feff}{list}nova.mp3\n#EXTINF:1,Banda - Ação\nD:\\outro\\a.mp3\nsumiu.mp3\nhttp://radio/x\n")).unwrap();
        let (id, n, lost) = import(&lib, &file).unwrap();
        assert_eq!((n, lost), (3, 1));
        assert_eq!(lib.playlist_tracks(id)[..2], [a, b]);
        assert_eq!(lib.playlists()[0].name, "Minha lista");
        std::fs::write(&file, "#EXTM3U\n").unwrap();
        assert!(import(&lib, &file).is_err(), "lista vazia não cria playlist");
    }

    #[test]
    fn old_encodings_and_file_links_are_read() {
        let e = parse(b"#EXTINF:3,Caf\xe9\nfile:///C:/M%C3%BAsica/a%20b.mp3\n", Path::new("/x"));
        assert_eq!(e[0].label, "Café");
        assert!(e[0].path.to_string_lossy().ends_with("M\u{c3}\u{ba}sica/a b.mp3") || e[0].path.to_string_lossy().contains("Música"));
    }
}
