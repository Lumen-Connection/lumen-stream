//! Runtime JavaScript externo para o yt-dlp.
//!
//! Desde o yt-dlp 2025.11.12, o YouTube exige um runtime JS externo (Deno é o
//! recomendado) para resolver os desafios de assinatura/n-param. Sem ele o
//! yt-dlp ainda funciona, mas com formatos limitados e mais 403. O componente
//! `yt-dlp-ejs` já vem embutido no executável oficial do yt-dlp; falta só o
//! runtime — baixado aqui sob demanda para `libs/`, como yt-dlp e ffmpeg.

use std::path::PathBuf;

use super::fs_utils::binary_path;
use super::DownloadEngine;

pub(super) fn deno_path(libs_dir: &PathBuf) -> PathBuf {
    binary_path(libs_dir, "deno")
}

/// Argumento `--js-runtimes` apontando para o Deno local, se já instalado.
pub(super) fn js_runtime_arg(libs_dir: &PathBuf) -> Option<String> {
    let deno = deno_path(libs_dir);
    super::binaries::is_usable(&deno)
        .then(|| format!("deno:{}", deno.to_string_lossy()))
}

impl DownloadEngine {
    /// Comando do yt-dlp já com o runtime JS configurado (quando presente).
    /// Todas as invocações do yt-dlp devem partir daqui.
    pub(crate) fn ytdlp_command(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(self.ytdlp_path());
        if let Some(rt) = js_runtime_arg(&self.libs_dir) {
            cmd.arg("--js-runtimes").arg(rt);
        }
        cmd
    }

    /// Garante o Deno em `libs/`. Idempotente: não faz nada se já existe.
    /// Best-effort — em caso de falha o yt-dlp segue funcionando sem runtime.
    pub async fn ensure_js_runtime(
        &self,
    ) -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>> {
        super::binaries::ensure_deno(&self.libs_dir).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_runtime_arg_only_when_deno_exists() {
        let dir = std::env::temp_dir().join("lumen_jsrt_arg");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(js_runtime_arg(&dir).is_none());
        std::fs::copy(std::env::current_exe().unwrap(), deno_path(&dir)).unwrap();
        let arg = js_runtime_arg(&dir).expect("deve gerar o argumento");
        assert!(arg.starts_with("deno:"));
        assert!(arg.ends_with(&*deno_path(&dir).to_string_lossy()));
    }
}
