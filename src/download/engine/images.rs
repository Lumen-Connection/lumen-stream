//! Imagens e GIF: argumentos do ffmpeg por formato e download de link direto.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::DownloadEngine;

/// Extensões reconhecidas num link direto de imagem.
const DIRECT: &[&str] = &[
    "gif", "jpg", "jpeg", "png", "webp", "avif", "bmp", "tif", "tiff", "ico", "heic", "heif", "svg",
];
const MAX_IMAGE_BYTES: u64 = 200 * 1024 * 1024;

pub(super) struct DirectImage {
    pub bytes: Vec<u8>,
    /// Extensão pelo conteúdo, não pelo link: sites servem WebP com nome .jpg.
    pub ext: &'static str,
    pub title: String,
}

/// O link aponta para um arquivo de imagem? Só pelo nome; quem confirma é o
/// conteúdo (há páginas terminadas em ".jpg").
fn looks_like_image(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url.trim()) else { return false };
    matches!(u.scheme(), "http" | "https")
        && u.path().rsplit_once('.').is_some_and(|(_, e)| DIRECT.contains(&e.to_ascii_lowercase().as_str()))
}

/// O GIF original por trás de uma página do Giphy ("…/gifs/nome-do-gif-ID").
pub(super) fn giphy_original(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?;
    if host != "giphy.com" && host != "www.giphy.com" {
        return None;
    }
    let mut seg = u.path_segments()?;
    if !matches!(seg.next()?, "gifs" | "stickers" | "embed") {
        return None;
    }
    let id = seg.next()?.rsplit('-').next()?;
    (id.len() > 5 && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| format!("https://i.giphy.com/{id}.gif"))
}

fn title_from_url(url: &str) -> String {
    let name = reqwest::Url::parse(url.trim())
        .ok()
        .and_then(|u| u.path().rsplit('/').next().map(str::to_string))
        .unwrap_or_default();
    let name = percent_decode(&name);
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s).trim();
    if stem.is_empty() { "imagem".into() } else { stem.into() }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Tipo da imagem pelos primeiros bytes.
pub(super) fn sniff_image(b: &[u8]) -> Option<&'static str> {
    let brand = |names: &[&[u8; 4]]| b.len() > 12 && &b[4..8] == b"ftyp" && names.iter().any(|n| &b[8..12] == *n);
    Some(match b {
        _ if b.starts_with(b"GIF8") => "gif",
        _ if b.starts_with(b"\xFF\xD8\xFF") => "jpg",
        _ if b.starts_with(b"\x89PNG") => "png",
        _ if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => "webp",
        _ if brand(&[b"avif", b"avis"]) => "avif",
        _ if brand(&[b"heic", b"heix", b"mif1", b"hevc"]) => "heic",
        _ if b.starts_with(b"BM") => "bmp",
        _ if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") => "tiff",
        _ if b.starts_with(b"\0\0\x01\0") => "ico",
        _ => {
            let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
            if !head.contains("<svg") || head.contains("<html") {
                return None;
            }
            "svg"
        }
    })
}

impl DownloadEngine {
    pub(super) async fn still_image(&self, input: &Path, out: &Path, format: &str) -> Result<(), String> {
        let mut cmd = tokio::process::Command::new(&self.ffmpeg_path);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(input)
            .args(still_args(input, format, 92, 0))
            .arg(out)
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let r = cmd.output().await.map_err(|e| e.to_string())?;
        if r.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&r.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        Err(format!("ffmpeg falhou ao converter: {last}"))
    }

    /// Baixa a imagem de um link direto. `None` quando o link não é de imagem:
    /// aí quem resolve é o yt-dlp.
    pub(super) async fn direct_image(&self, url: &str) -> Option<DirectImage> {
        if !looks_like_image(url) {
            return None;
        }
        let http = reqwest::Client::builder()
            .user_agent("Mozilla/5.0")
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .ok()?;
        // Sem o Accept de imagem o Giphy responde com uma página no lugar do GIF.
        let mut resp = http.get(url.trim()).header("Accept", "image/*").send().await.ok()?;
        if !resp.status().is_success() || resp.content_length().unwrap_or(0) > MAX_IMAGE_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.ok()? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() as u64 > MAX_IMAGE_BYTES {
                return None;
            }
        }
        let ext = sniff_image(&bytes)?;
        Some(DirectImage { bytes, ext, title: title_from_url(url) })
    }
}

/// Grava sem passar por cima de outro arquivo: link direto costuma ter nome
/// repetido ("giphy.gif", "image.png").
pub(super) fn save_image(img: &DirectImage, wanted: &Path) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let stem = wanted.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "imagem".into());
    let dir = wanted.parent().unwrap_or_else(|| Path::new("."));
    for n in 1.. {
        let name = if n == 1 { format!("{stem}.{}", img.ext) } else { format!("{stem} ({n}).{}", img.ext) };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(&img.bytes)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Largura (0 = a original) e quadros por segundo (0 = os originais) de um GIF.
/// Vem da tela como "gif:480:12".
pub(super) fn gif_options(preset: &str, from_image: bool) -> (u32, u32) {
    // Imagem parada não aguenta o filtro de quadros: ele engole o único que há.
    let mut p = preset.strip_prefix("gif:").unwrap_or_default().split(':').map(|v| v.parse().ok());
    let (w, fps) = if from_image { (0, 0) } else { (480, 12) };
    (p.next().flatten().unwrap_or(w), p.next().flatten().unwrap_or(fps))
}

pub(super) fn gif_filter(width: u32, fps: u32) -> String {
    let mut f = String::new();
    if fps > 0 {
        f += &format!("fps={fps},");
    }
    if width > 0 {
        // O min evita esticar um vídeo menor que a largura pedida.
        f += &format!("scale='min({width},iw)':-1:flags=lanczos,");
    }
    f + "split[a][b];[a]palettegen[p];[b][p]paletteuse"
}

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Formatos que o crate `image` não abre: passam pelo ffmpeg antes do PDF.
pub(super) fn needs_ffmpeg_decode(path: &Path) -> bool {
    !matches!(ext_of(path).as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "ico")
}

/// Argumentos, depois do `-i`, para gravar `input` como uma imagem parada.
pub(super) fn still_args(input: &Path, format: &str, quality: u32, max_width: u32) -> Vec<String> {
    let ext = ext_of(input);
    let alpha = matches!(ext.as_str(), "png" | "webp" | "gif" | "psd" | "tif" | "tiff" | "avif" | "ico" | "tga");
    let quality = quality.min(100);
    let mut pre = String::new();
    if max_width > 0 {
        pre = format!("scale='min({max_width},iw)':-2,");
    }
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    match format {
        // JPG não tem transparência: sem o fundo branco, ela vira preto ou lixo.
        "jpg" | "jpeg" if alpha => push(&["-filter_complex", &format!(
            "[0:v]{pre}format=rgba,split[s][b];[b]drawbox=t=fill:c=white:replace=1[w];[w][s]overlay=format=auto,format=yuvj444p"
        )]),
        // No AVIF a transparência é um segundo fluxo, em cinza.
        "avif" if alpha => push(&["-filter_complex", &format!(
            "[0:v]{pre}format=yuva444p,split[s][b];[s]format=yuv420p[c];[b]alphaextract,format=gray[m]"
        ), "-map", "[c]", "-map", "[m]"]),
        "avif" => push(&["-vf", &format!("{pre}format=yuv420p")]),
        // Sem pedir, o ffmpeg escolhe um formato de cor sem transparência.
        "webp" if alpha => push(&["-vf", &format!("{pre}format=yuva420p")]),
        // O Windows só aceita ICO quadrado de até 256 px.
        "ico" => push(&["-vf", &format!(
            "{pre}scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease,format=rgba,pad='max(iw,ih)':'max(iw,ih)':-1:-1:color=#00000000"
        )]),
        _ if !pre.is_empty() => push(&["-vf", pre.trim_end_matches(',')]),
        _ => {}
    }
    match format {
        "jpg" | "jpeg" => push(&["-q:v", &(2 + (100 - quality) * 29 / 100).to_string()]),
        "webp" => push(&["-quality", &quality.to_string()]),
        "png" => push(&["-compression_level", "9"]),
        "avif" => push(&[
            "-c:v", "libaom-av1", "-still-picture", "1", "-cpu-used", "6", "-crf", &(55 - quality * 45 / 100).to_string(),
        ]),
        "ico" => push(&["-c:v", "png"]),
        _ => {}
    }
    // GIF para WebP continua animado; nos outros fica o primeiro quadro.
    if ext == "gif" && format == "webp" {
        push(&["-loop", "0"]);
    } else {
        push(&["-frames:v", "1"]);
        if matches!(format, "jpg" | "jpeg" | "png" | "bmp" | "tiff") {
            push(&["-update", "1"]);
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_direct_image_links() {
        assert!(looks_like_image("https://x.com/a/gato.GIF?x=1"));
        assert!(looks_like_image("https://x.com/foto.avif"));
        assert!(!looks_like_image("https://giphy.com/gifs/cat-JIX9t2j0ZTN9S"));
        assert!(!looks_like_image("https://x.com/video.mp4"));
        assert!(!looks_like_image("ytsearch1:algo.gif"));
        assert_eq!(title_from_url("https://x.com/a/Meu%20gato%20%C3%A9.gif?x=1"), "Meu gato é");
        assert_eq!(title_from_url("https://x.com/.gif"), "imagem");
    }

    #[test]
    fn finds_the_original_behind_a_giphy_page() {
        let gif = Some("https://i.giphy.com/JIX9t2j0ZTN9S.gif".to_string());
        assert_eq!(giphy_original("https://giphy.com/gifs/cat-kitten-JIX9t2j0ZTN9S?x=1"), gif);
        assert_eq!(giphy_original("https://giphy.com/gifs/JIX9t2j0ZTN9S"), gif);
        assert_eq!(giphy_original("https://giphy.com/search/cat"), None);
        assert_eq!(giphy_original("https://tenor.com/view/cat-gif-18110512"), None);
    }

    #[test]
    fn sniffs_by_content() {
        assert_eq!(sniff_image(b"GIF89a....."), Some("gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff_image(b"\0\0\0\x20ftypavif\0\0\0\0"), Some("avif"));
        assert_eq!(sniff_image(b"<?xml version=\"1.0\"?><svg xmlns"), Some("svg"));
        assert_eq!(sniff_image(b"<!doctype html><html><svg>"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn saving_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let img = DirectImage { bytes: b"GIF89a".to_vec(), ext: "gif", title: String::new() };
        let a = save_image(&img, &dir.path().join("giphy.mp4")).unwrap();
        let b = save_image(&img, &dir.path().join("giphy.mp4")).unwrap();
        assert_eq!(a.file_name().unwrap(), "giphy.gif");
        assert_eq!(b.file_name().unwrap(), "giphy (2).gif");
    }

    #[test]
    fn gif_options_default_by_source() {
        assert_eq!(gif_options("", false), (480, 12));
        assert_eq!(gif_options("720", false), (480, 12), "preset de vídeo não vale aqui");
        assert_eq!(gif_options("gif:0:24", false), (0, 24));
        assert_eq!(gif_options("", true), (0, 0));
        assert!(!gif_filter(0, 0).contains("scale"));
    }

    #[test]
    fn still_images_keep_one_frame() {
        let one = |i: &str, f: &str| still_args(Path::new(i), f, 90, 0).join(" ");
        assert!(one("a.gif", "png").contains("-frames:v 1 -update 1"));
        assert!(!one("a.gif", "webp").contains("-frames:v"));
        assert!(one("a.png", "avif").contains("alphaextract"));
        assert!(!one("a.jpg", "avif").contains("alphaextract"));
        assert!(!one("a.png", "png").contains("-q:v"));
    }
}
