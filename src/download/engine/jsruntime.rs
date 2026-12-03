//! Runtime JavaScript externo para o yt-dlp.
//!
//! Desde o yt-dlp 2025.11.12, o YouTube exige um runtime JS externo (Deno é o
//! recomendado) para resolver os desafios de assinatura/n-param. Sem ele o
//! yt-dlp ainda funciona, mas com formatos limitados e mais 403. O componente
//! `yt-dlp-ejs` já vem embutido no executável oficial do yt-dlp; falta só o
//! runtime — baixado aqui sob demanda para `libs/`, como yt-dlp e ffmpeg.

use std::path::{Path, PathBuf};

use super::fs_utils::binary_path;
use super::DownloadEngine;

/// Asset do release do Deno para a plataforma atual (zip com um único binário).
fn deno_asset() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("deno-x86_64-pc-windows-msvc.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("deno-x86_64-unknown-linux-gnu.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("deno-aarch64-unknown-linux-gnu.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("deno-aarch64-apple-darwin.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("deno-x86_64-apple-darwin.zip")
    } else {
        None
    }
}

pub(super) fn deno_path(libs_dir: &PathBuf) -> PathBuf {
    binary_path(libs_dir, "deno")
}

/// Argumento `--js-runtimes` apontando para o Deno local, se já instalado.
pub(super) fn js_runtime_arg(libs_dir: &PathBuf) -> Option<String> {
    let deno = deno_path(libs_dir);
    deno.is_file()
        .then(|| format!("deno:{}", deno.to_string_lossy()))
}

impl DownloadEngine {
    /// Comando do yt-dlp já com o runtime JS configurado (quando presente).
    /// Todas as invocações do yt-dlp devem partir daqui.
    pub(super) fn ytdlp_command(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(self.ytdlp_path());
        if let Some(rt) = js_runtime_arg(&self.libs_dir) {
            cmd.arg("--js-runtimes").arg(rt);
        }
        cmd
    }

    /// Garante o Deno em `libs/`. Idempotente: não faz nada se já existe.
    /// Best-effort — em caso de falha o yt-dlp segue funcionando sem runtime.
    pub async fn ensure_js_runtime(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let target = deno_path(&self.libs_dir);
        if target.is_file() {
            return Ok(target);
        }
        let asset = deno_asset().ok_or("plataforma sem build oficial do Deno")?;
        let url = format!("https://github.com/denoland/deno/releases/latest/download/{asset}");
        crate::applog::info("baixando runtime JS (Deno) para o yt-dlp");
        let bytes = reqwest::get(&url).await?.error_for_status()?.bytes().await?;
        let dest = target.clone();
        tokio::task::spawn_blocking(move || extract_single_binary(bytes.as_ref(), &dest))
            .await
            .map_err(|e| e.to_string())??;
        crate::applog::info("Deno instalado");
        Ok(target)
    }
}

/// Extrai do zip o binário do Deno para `dest`, gravando num `.tmp` e renomeando
/// no fim — um download interrompido nunca deixa um executável pela metade.
fn extract_single_binary(zip_bytes: &[u8], dest: &Path) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let wanted = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("destino inválido")?
        .to_string();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = f
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
        if f.is_dir() || name.as_deref() != Some(wanted.as_str()) {
            continue;
        }
        let tmp = dest.with_extension("download.tmp");
        {
            let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
        return Ok(());
    }
    Err(format!("{wanted} não encontrado no zip do Deno"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            for (name, data) in entries {
                z.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn js_runtime_arg_only_when_deno_exists() {
        let dir = std::env::temp_dir().join("lumen_jsrt_arg");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(js_runtime_arg(&dir).is_none());
        std::fs::write(deno_path(&dir), b"x").unwrap();
        let arg = js_runtime_arg(&dir).expect("deve gerar o argumento");
        assert!(arg.starts_with("deno:"));
        assert!(arg.ends_with(&*deno_path(&dir).to_string_lossy()));
    }

    #[test]
    fn extracts_only_the_deno_binary() {
        let dir = std::env::temp_dir().join("lumen_jsrt_zip");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = deno_path(&dir);
        let wanted = dest.file_name().unwrap().to_str().unwrap().to_string();
        let bytes = zip_with(&[("LICENSE", b"lic"), (&wanted, b"binario")]);
        extract_single_binary(&bytes, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"binario");
        assert!(!dest.with_extension("download.tmp").exists());
    }

    #[test]
    fn missing_binary_in_zip_is_an_error() {
        let dir = std::env::temp_dir().join("lumen_jsrt_zip_missing");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = zip_with(&[("README.md", b"nada")]);
        assert!(extract_single_binary(&bytes, &deno_path(&dir)).is_err());
        assert!(!deno_path(&dir).exists());
    }
}
