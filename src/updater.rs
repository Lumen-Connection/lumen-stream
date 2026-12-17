//! Atualizador do próprio Volumen via GitHub Releases.
//!
//! Fluxo: consulta o release mais recente do repositório oficial, compara com a
//! versão compilada e, se houver uma mais nova, baixa o instalador (instalação
//! normal) ou o zip portátil (exe solto), confere o SHA-256 contra o
//! `SHA256SUMS.txt` publicado no mesmo release e aplica a atualização.
//!
//! Privacidade: a única chamada é um GET anônimo à API pública do GitHub —
//! nenhum identificador do usuário ou da máquina é enviado.

use std::path::{Path, PathBuf};

const REPO: &str = "Lumen-Connection/lumen-stream";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";
const PORTABLE_ASSET: &str = "lumen-stream-windows.zip";
const USER_AGENT: &str = concat!("lumen-stream-updater/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInfo {
    /// Versão sem o "v" (ex.: "1.2.0").
    pub version: String,
    pub notes: String,
    pub page_url: String,
    pub installer: Option<Asset>,
    pub portable: Option<Asset>,
    pub checksums: Option<Asset>,
}

/// Como este exe foi instalado — define o que baixar e como substituir.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InstallKind {
    /// Instalado pelo Inno Setup (há `unins000.exe` ao lado do exe).
    Installer,
    /// Exe solto, extraído do zip portátil.
    Portable,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading { version: String, progress: f32 },
    /// Baixado e verificado; pronto para aplicar (o app vai fechar).
    Ready { version: String, file: PathBuf },
    Error(String),
}

/// Compara versões semver ("v" opcional). Pre-releases nunca são oferecidos
/// a quem está numa versão estável, e versões inválidas não contam como novas.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    match (parse(remote), parse(current)) {
        (Some(r), Some(c)) => {
            if !r.pre.is_empty() && c.pre.is_empty() {
                return false;
            }
            r > c
        }
        _ => false,
    }
}

/// Interpreta a resposta de `GET /repos/{repo}/releases/latest`.
pub fn parse_release(json: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("release sem tag_name")?;
    let assets: Vec<Asset> = v["assets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Asset {
                        name: x["name"].as_str()?.to_string(),
                        url: x["browser_download_url"].as_str()?.to_string(),
                        size: x["size"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let find = |pred: &dyn Fn(&str) -> bool| assets.iter().find(|a| pred(&a.name)).cloned();
    Ok(ReleaseInfo {
        version: tag.trim_start_matches('v').to_string(),
        notes: v["body"].as_str().unwrap_or("").trim().to_string(),
        page_url: v["html_url"].as_str().unwrap_or("").to_string(),
        // O mesmo instalador sai com os dois nomes: o antigo é o que as versões
        // anteriores à troca de marca procuram.
        installer: ["Volumen-Setup-", "LumenStream-Setup-"]
            .iter()
            .find_map(|p| find(&|n| n.starts_with(p) && n.ends_with(".exe"))),
        portable: find(&|n| n == PORTABLE_ASSET),
        checksums: find(&|n| n == CHECKSUMS_ASSET),
    })
}

/// Procura o hash de `file_name` num arquivo no formato do `sha256sum`
/// (`<hex>  <nome>` ou `<hex> *<nome>`).
pub fn checksum_for(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == file_name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

pub fn install_kind() -> InstallKind {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("unins000.exe").is_file()))
        .unwrap_or(false);
    if installed {
        InstallKind::Installer
    } else {
        InstallKind::Portable
    }
}

/// O asset a baixar para este tipo de instalação.
pub fn asset_for(info: &ReleaseInfo, kind: InstallKind) -> Option<&Asset> {
    match kind {
        InstallKind::Installer => info.installer.as_ref().or(info.portable.as_ref()),
        InstallKind::Portable => info.portable.as_ref(),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())
}

pub async fn fetch_latest() -> Result<ReleaseInfo, String> {
    // Só numa compilação de teste: aponta para um servidor local com um release falso.
    // Na compilação normal a variável não existe e isto é sempre o GitHub.
    let url = match option_env!("LUMEN_UPDATE_API") {
        Some(test) => test.to_string(),
        None => format!("https://api.github.com/repos/{REPO}/releases/latest"),
    };
    let resp = client()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let text = resp.text().await.map_err(|e| e.to_string())?;
    parse_release(&text)
}

/// Baixa `asset` para a pasta de updates e confere o SHA-256. Sem
/// `SHA256SUMS.txt` no release, ou com hash divergente, nada é aplicado.
pub async fn download_verified(
    info: &ReleaseInfo,
    asset: &Asset,
    on_progress: impl Fn(f32),
) -> Result<PathBuf, String> {
    let sums_asset = info
        .checksums
        .as_ref()
        .ok_or("o release não publica SHA256SUMS.txt — atualização recusada")?;
    let http = client()?;
    let sums = http
        .get(&sums_asset.url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let expected = checksum_for(&sums, &asset.name)
        .ok_or_else(|| format!("{} não consta em SHA256SUMS.txt", asset.name))?;

    let mut resp = http
        .get(&asset.url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(asset.size).max(1);
    let mut bytes: Vec<u8> = Vec::with_capacity(total as usize);
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        on_progress((bytes.len() as f32 / total as f32).min(1.0));
    }

    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(format!(
            "hash divergente para {} (esperado {expected}, obtido {actual})",
            asset.name
        ));
    }

    let dir = updates_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&asset.name);
    crate::paths::write_atomic(&dest, &bytes).map_err(|e| e.to_string())?;
    Ok(dest)
}

fn updates_dir() -> PathBuf {
    crate::paths::data_dir().join("updates")
}

/// Remove sobras de atualizações anteriores: instaladores/zip baixados e o
/// exe antigo renomeado na troca portátil. Chamado na abertura do app.
pub fn cleanup_leftovers() {
    let _ = std::fs::remove_dir_all(updates_dir());
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_exe_path(&exe));
    }
}

fn old_exe_path(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}

/// Aplica a atualização baixada. Em caso de sucesso o chamador deve fechar o
/// app logo em seguida: o instalador (ou o novo exe) já foi iniciado.
pub fn apply(file: &Path) -> Result<(), String> {
    let is_installer = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if is_installer {
        run_installer(file)
    } else {
        swap_portable(file)
    }
}

/// Instalador Inno Setup em modo silencioso. `/RELAUNCH` é um parâmetro nosso
/// (ver installer.iss) que reabre o app ao final — no modo silencioso a
/// entrada padrão "Executar Volumen" é pulada.
fn run_installer(installer: &Path) -> Result<(), String> {
    std::process::Command::new(installer)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/RELAUNCH"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("não foi possível iniciar o instalador: {e}"))
}

/// Troca o exe portátil: no Windows um exe em execução não pode ser apagado,
/// mas pode ser renomeado. Renomeia o atual para `.old.exe`, coloca o novo no
/// lugar e o inicia; o `.old.exe` é apagado na próxima abertura.
fn swap_portable(zip_path: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("nome do executável inválido")?
        .to_string();
    let new_exe = exe.with_extension("new.exe");
    extract_exe(zip_path, &new_exe)?;

    let old = old_exe_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("não foi possível mover o exe atual: {e}"))?;
    if let Err(e) = std::fs::rename(&new_exe, &exe) {
        // Desfaz: o app continua utilizável na versão atual.
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("não foi possível instalar o novo exe ({exe_name}): {e}"));
    }
    std::process::Command::new(&exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("atualizado, mas não foi possível reabrir: {e}"))
}

/// Extrai do zip portátil o `lumen-stream.exe` para `dest`.
fn extract_exe(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
        let is_exe = f
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .is_some_and(|n| n == "lumen-stream.exe");
        if !is_exe {
            continue;
        }
        let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
        return Ok(());
    }
    Err("lumen-stream.exe não encontrado no zip".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_JSON: &str = r#"{
        "tag_name": "v1.2.0",
        "html_url": "https://github.com/Lumen-Connection/lumen-stream/releases/tag/v1.2.0",
        "body": "Novidades\n- coisa",
        "assets": [
            {"name": "LumenStream-Setup-1.2.0.exe", "browser_download_url": "https://x/setup.exe", "size": 100},
            {"name": "lumen-stream-windows.zip", "browser_download_url": "https://x/p.zip", "size": 50},
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://x/sums", "size": 1}
        ]
    }"#;

    #[test]
    fn newer_version_detection() {
        assert!(is_newer("v1.2.0", "1.1.2"));
        assert!(is_newer("1.1.10", "1.1.9"));
        assert!(!is_newer("v1.1.2", "1.1.2"));
        assert!(!is_newer("1.1.1", "1.1.2"));
        assert!(!is_newer("lixo", "1.1.2"));
        assert!(!is_newer("2.0.0-beta.1", "1.1.2"), "pre-release não é oferecido");
        assert!(is_newer("2.0.0-beta.2", "2.0.0-beta.1"));
    }

    #[test]
    fn parses_github_release() {
        let r = parse_release(RELEASE_JSON).unwrap();
        assert_eq!(r.version, "1.2.0");
        assert!(r.notes.starts_with("Novidades"));
        assert_eq!(r.installer.unwrap().name, "LumenStream-Setup-1.2.0.exe");
        assert_eq!(r.portable.unwrap().size, 50);
        assert_eq!(r.checksums.unwrap().url, "https://x/sums");
    }

    #[test]
    fn prefers_the_installer_with_the_new_name() {
        let json = RELEASE_JSON.replace(
            r#""assets": ["#,
            r#""assets": [{"name": "Volumen-Setup-1.2.0.exe", "browser_download_url": "https://x/novo.exe", "size": 100},"#,
        );
        assert_eq!(parse_release(&json).unwrap().installer.unwrap().name, "Volumen-Setup-1.2.0.exe");
    }

    #[test]
    fn release_without_tag_is_an_error() {
        assert!(parse_release(r#"{"assets": []}"#).is_err());
    }

    #[test]
    fn asset_choice_follows_install_kind() {
        let mut r = parse_release(RELEASE_JSON).unwrap();
        assert!(asset_for(&r, InstallKind::Installer).unwrap().name.ends_with(".exe"));
        assert_eq!(asset_for(&r, InstallKind::Portable).unwrap().name, PORTABLE_ASSET);
        r.installer = None;
        assert_eq!(asset_for(&r, InstallKind::Installer).unwrap().name, PORTABLE_ASSET);
    }

    #[test]
    fn checksum_lookup() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  LumenStream-Setup-1.2.0.exe\n{}  *lumen-stream-windows.zip\n",
            "B".repeat(64)
        );
        assert_eq!(checksum_for(&sums, "LumenStream-Setup-1.2.0.exe"), Some(h));
        assert_eq!(
            checksum_for(&sums, "lumen-stream-windows.zip"),
            Some("b".repeat(64))
        );
        assert_eq!(checksum_for(&sums, "outro.exe"), None);
        assert_eq!(checksum_for("curto  x.exe", "x.exe"), None);
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn extracts_exe_from_portable_zip() {
        use std::io::Write;
        let dir = std::env::temp_dir().join("lumen_updater_zip");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("p.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("README.txt", o).unwrap();
            z.write_all(b"x").unwrap();
            z.start_file("lumen-stream.exe", o).unwrap();
            z.write_all(b"novo exe").unwrap();
            z.finish().unwrap();
        }
        let dest = dir.join("out.exe");
        extract_exe(&zip_path, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"novo exe");
    }
}
