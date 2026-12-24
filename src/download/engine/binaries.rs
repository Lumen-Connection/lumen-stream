//! Instalação dos binários auxiliares (yt-dlp, ffmpeg e Deno) em `libs/`.
//!
//! Regras que valem para os três:
//! - nada entra em `libs/` sem o SHA-256 bater com o publicado no release;
//! - o arquivo novo é gravado num `.tmp` e renomeado por cima do antigo. Uma
//!   atualização que falha (sem rede, hash errado, disco cheio) nunca deixa o
//!   app sem o binário que já funcionava.

use std::path::{Path, PathBuf};

use super::fs_utils::binary_path;

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const YTDLP_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const FFMPEG_API: &str = "https://api.github.com/repos/boul2gom/ffmpeg-builds/releases/latest";
const DENO_BASE: &str = "https://github.com/denoland/deno/releases/latest/download";

/// Nome do executável do yt-dlp no release, por plataforma.
fn ytdlp_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("yt-dlp.exe"),
        ("windows", "aarch64") => Some("yt-dlp_arm64.exe"),
        ("linux", "x86_64") => Some("yt-dlp_linux"),
        ("linux", "aarch64") => Some("yt-dlp_linux_aarch64"),
        ("macos", _) => Some("yt-dlp_macos"),
        _ => None,
    }
}

fn ffmpeg_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("ffmpeg-windows-x64.zip"),
        ("windows", "aarch64") => Some("ffmpeg-windows-arm64.zip"),
        ("linux", "x86_64") => Some("ffmpeg-linux-x64.zip"),
        ("linux", "aarch64") => Some("ffmpeg-linux-arm64.zip"),
        ("macos", "x86_64") => Some("ffmpeg-osx-x64.zip"),
        ("macos", "aarch64") => Some("ffmpeg-osx-arm64.zip"),
        _ => None,
    }
}

/// Asset do Deno (zip com um único binário).
fn deno_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("deno-x86_64-pc-windows-msvc.zip"),
        ("linux", "x86_64") => Some("deno-x86_64-unknown-linux-gnu.zip"),
        ("linux", "aarch64") => Some("deno-aarch64-unknown-linux-gnu.zip"),
        ("macos", "aarch64") => Some("deno-aarch64-apple-darwin.zip"),
        ("macos", "x86_64") => Some("deno-x86_64-apple-darwin.zip"),
        _ => None,
    }
}

/// O que a abertura está baixando agora.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub name: &'static str,
    /// Quantos já foram e quantos são ao todo.
    pub done: usize,
    pub of: usize,
    pub got: u64,
    /// Zero enquanto o servidor não diz o tamanho.
    pub total: u64,
}

impl Setup {
    /// Quanto do trabalho todo já foi, de 0 a 1.
    pub fn fraction(&self) -> f32 {
        let part = if self.total > 0 { (self.got as f32 / self.total as f32).min(1.0) } else { 0.0 };
        (self.done as f32 + part) / self.of.max(1) as f32
    }
}

static SETUP: std::sync::Mutex<Option<Setup>> = std::sync::Mutex::new(None);

/// `None` quando não há nada a baixar.
pub fn setup() -> Option<Setup> {
    SETUP.lock().unwrap().clone()
}

fn set_setup(s: Option<Setup>) {
    *SETUP.lock().unwrap() = s;
}

fn client() -> Res<reqwest::Client> {
    Ok(reqwest::Client::builder()
        // A API do GitHub recusa pedidos sem User-Agent.
        .user_agent("lumen-stream")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()?)
}

async fn get_text(url: &str) -> Res<String> {
    Ok(client()?.get(url).send().await?.error_for_status()?.text().await?)
}

async fn get_bytes(url: &str) -> Res<Vec<u8>> {
    let mut resp = client()?.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut out = Vec::with_capacity(total as usize);
    while let Some(part) = resp.chunk().await? {
        out.extend_from_slice(&part);
        // Só anota quando a abertura está esperando por isto.
        if let Some(s) = SETUP.lock().unwrap().as_mut() {
            (s.got, s.total) = (out.len() as u64, total);
        }
    }
    Ok(out)
}

fn ensure_hash(bytes: &[u8], expected: &str, name: &str) -> Result<(), String> {
    let actual = crate::updater::sha256_hex(bytes);
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    Err(format!("{name}: SHA-256 não confere (esperado {expected}, obtido {actual})"))
}

/// Hash de um arquivo `.sha256sum`. Aceita o formato do `sha256sum`
/// (`<hash>  <arquivo>`) e o do PowerShell (`Hash : <HASH>`), que o Deno usa
/// nos builds de Windows: basta achar a palavra de 64 dígitos hexadecimais.
fn first_sha256(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|w| w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|w| w.to_lowercase())
}

/// URL e SHA-256 de um asset na resposta da API de releases do GitHub.
fn asset_from_release(json: &str, name: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == name)?;
    let url = asset["browser_download_url"].as_str()?.to_string();
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_string();
    Some((url, digest))
}

/// O destino só muda quando o conteúdo está inteiro no disco.
fn install_file(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::paths::write_atomic(dest, bytes)
        .and_then(|_| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        })
        .map_err(|e| format!("não foi possível gravar {}: {e}", dest.display()))
}

/// O arquivo existe e começa como um executável. Uma queda de energia logo após
/// baixar já deixou `yt-dlp.exe` com o tamanho certo e só zeros dentro: existir
/// não basta, e sem esta checagem todo download falhava até reinstalar o app.
pub(super) fn is_usable(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok()
        && is_executable_magic(&magic)
}

fn is_executable_magic(m: &[u8; 4]) -> bool {
    if cfg!(windows) {
        m.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        // Mach-O de 64 bits ou universal.
        matches!(m, [0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe])
    } else {
        // ELF, ou script (o yt-dlp também é distribuído como zipapp).
        m == b"\x7fELF" || m.starts_with(b"#!")
    }
}

/// Extrai do zip apenas o executável com o nome de `dest`.
fn install_from_zip(dest: &Path, zip_bytes: &[u8]) -> Result<(), String> {
    use std::io::Read;
    let wanted = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("destino inválido")?
        .to_string();
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = f
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
        if f.is_dir() || name.as_deref() != Some(wanted.as_str()) {
            continue;
        }
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out).map_err(|e| e.to_string())?;
        return install_file(dest, &out);
    }
    Err(format!("{wanted} não encontrado no pacote baixado"))
}

async fn blocking<F>(f: F) -> Res<()>
where
    F: FnOnce() -> Result<(), String> + Send + 'static,
{
    Ok(tokio::task::spawn_blocking(f).await??)
}

/// Instala ou atualiza o yt-dlp. Se o executável local já é o do release mais
/// recente (mesmo hash), não baixa nada. Devolve `true` quando trocou o arquivo.
pub(super) async fn update_ytdlp(libs: &Path) -> Res<bool> {
    let dest = binary_path(&libs.to_path_buf(), "yt-dlp");
    let asset = ytdlp_asset().ok_or("plataforma sem build oficial do yt-dlp")?;
    let sums = get_text(&format!("{YTDLP_BASE}/SHA2-256SUMS")).await?;
    let expected = crate::updater::checksum_for(&sums, asset)
        .ok_or_else(|| format!("{asset} não consta em SHA2-256SUMS"))?;

    let (local, want) = (dest.clone(), expected.clone());
    let up_to_date = tokio::task::spawn_blocking(move || {
        std::fs::read(local).is_ok_and(|b| ensure_hash(&b, &want, "").is_ok())
    })
    .await?;
    if up_to_date {
        return Ok(false);
    }

    let bytes = get_bytes(&format!("{YTDLP_BASE}/{asset}")).await?;
    blocking(move || {
        ensure_hash(&bytes, &expected, asset)?;
        install_file(&dest, &bytes)
    })
    .await?;
    Ok(true)
}

async fn install_ffmpeg(libs: &Path) -> Res<()> {
    let dest = binary_path(&libs.to_path_buf(), "ffmpeg");
    let asset = ffmpeg_asset().ok_or("plataforma sem build do ffmpeg")?;
    let release = get_text(FFMPEG_API).await?;
    let (url, expected) = asset_from_release(&release, asset)
        .ok_or_else(|| format!("{asset} não encontrado no release do ffmpeg"))?;
    let bytes = get_bytes(&url).await?;
    blocking(move || {
        ensure_hash(&bytes, &expected, asset)?;
        install_from_zip(&dest, &bytes)
    })
    .await
}

/// Garante yt-dlp e ffmpeg em `libs/`, baixando só o que faltar.
pub(super) async fn ensure_core(libs: &Path) -> Res<PathBuf> {
    let res = install_missing(libs).await;
    set_setup(None);
    res?;
    Ok(binary_path(&libs.to_path_buf(), "ffmpeg"))
}

async fn install_missing(libs: &Path) -> Res<()> {
    let mut missing = vec!["yt-dlp", "ffmpeg"];
    missing.retain(|name| !is_usable(&binary_path(&libs.to_path_buf(), name)));
    for (done, name) in missing.iter().copied().enumerate() {
        crate::applog::info(&format!("baixando {name}"));
        set_setup(Some(Setup { name, done, of: missing.len(), got: 0, total: 0 }));
        if name == "ffmpeg" {
            install_ffmpeg(libs).await?;
        } else {
            update_ytdlp(libs).await?;
        }
    }
    Ok(())
}

/// Garante o Deno, usado pelo yt-dlp nos desafios em JavaScript do YouTube.
pub(super) async fn ensure_deno(libs: &Path) -> Res<PathBuf> {
    let dest = binary_path(&libs.to_path_buf(), "deno");
    if is_usable(&dest) {
        return Ok(dest);
    }
    let asset = deno_asset().ok_or("plataforma sem build oficial do Deno")?;
    crate::applog::info("baixando runtime JS (Deno) para o yt-dlp");
    let sums = get_text(&format!("{DENO_BASE}/{asset}.sha256sum")).await?;
    let expected = first_sha256(&sums).ok_or("o release do Deno não publicou o SHA-256")?;
    let bytes = get_bytes(&format!("{DENO_BASE}/{asset}")).await?;
    let target = dest.clone();
    blocking(move || {
        ensure_hash(&bytes, &expected, asset)?;
        install_from_zip(&target, &bytes)
    })
    .await?;
    crate::applog::info("Deno instalado");
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lumen_bin_{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    #[test]
    fn extracts_only_the_wanted_binary() {
        let dest = dir("zip").join("deno.exe");
        let bytes = zip_with(&[("LICENSE", b"lic"), ("bin/deno.exe", b"binario")]);
        install_from_zip(&dest, &bytes).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"binario");
        assert_eq!(std::fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
    }

    // O contrato que faltava: falhar ao atualizar não pode apagar o que havia.
    #[test]
    fn failed_install_keeps_the_previous_binary() {
        let dest = dir("keep").join("deno.exe");
        std::fs::write(&dest, b"antigo").unwrap();
        assert!(install_from_zip(&dest, &zip_with(&[("README.md", b"nada")])).is_err());
        assert!(install_from_zip(&dest, b"isto nao e um zip").is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"antigo");
        install_file(&dest, b"novo").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"novo");
    }

    #[test]
    fn a_zeroed_or_empty_binary_is_not_usable() {
        let f = dir("magic").join("yt-dlp.exe");
        assert!(!is_usable(&f), "não existe");
        std::fs::write(&f, b"").unwrap();
        assert!(!is_usable(&f));
        std::fs::write(&f, vec![0u8; 4096]).unwrap();
        assert!(!is_usable(&f));
        // O executável dos próprios testes é, por definição, válido.
        assert!(is_usable(&std::env::current_exe().unwrap()));
    }

    #[test]
    fn setup_progress_adds_up_over_every_download() {
        let s = |done, got, total| Setup { name: "ffmpeg", done, of: 2, got, total }.fraction();
        assert_eq!(s(0, 0, 0), 0.0, "sem tamanho ainda");
        assert_eq!(s(0, 50, 100), 0.25);
        assert_eq!(s(1, 0, 100), 0.5);
        assert_eq!(s(1, 200, 100), 1.0, "nunca passa do fim");
    }

    #[test]
    fn hash_must_match() {
        let h = crate::updater::sha256_hex(b"abc");
        assert!(ensure_hash(b"abc", &h.to_uppercase(), "x").is_ok());
        assert!(ensure_hash(b"abd", &h, "x").is_err());
    }

    #[test]
    fn reads_sha256_in_both_published_formats() {
        let h = "a".repeat(64);
        assert_eq!(first_sha256(&format!("{h}  deno.zip")).as_deref(), Some(h.as_str()));
        let ps = format!("Algorithm : SHA256\r\nHash      : {}\r\nPath : D:\\a", h.to_uppercase());
        assert_eq!(first_sha256(&ps).as_deref(), Some(h.as_str()));
        assert_eq!(first_sha256("nada aqui"), None);
    }

    #[test]
    fn finds_asset_url_and_digest() {
        let json = r#"{"assets":[
            {"name":"a.zip","browser_download_url":"https://x/a.zip","digest":"sha256:aa"},
            {"name":"b.zip","browser_download_url":"https://x/b.zip"}]}"#;
        assert_eq!(
            asset_from_release(json, "a.zip"),
            Some(("https://x/a.zip".into(), "aa".into()))
        );
        // Sem hash publicado não há o que verificar: recusa.
        assert_eq!(asset_from_release(json, "b.zip"), None);
    }
}
