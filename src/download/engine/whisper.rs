use std::path::{Path, PathBuf};

use super::fs_utils::{find_named, find_output};
use super::DownloadEngine;

/// Programa do Whisper para Windows, numa versão fixa. As versões numeradas
/// (v1.9.x) saem sem os programas prontos, então "a mais recente" dá 404.
#[cfg(windows)]
const WHISPER_ZIP: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
/// SHA-256 publicado desse arquivo: nada é executado sem conferir.
#[cfg(windows)]
const WHISPER_ZIP_SHA256: &str = "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b";

fn matches_sha256(bytes: &[u8], hex: &str) -> bool {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == hex
}

impl DownloadEngine {
    pub async fn transcribe(
        &self,
        input: &str,
        lang: &str,
        translate: bool,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let input_path = PathBuf::from(input);
        let folder = input_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = input_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "audio".to_string());
        // O `.lrc` traz o tempo de cada linha, e a aba Letra acompanha a música.
        // Um que já exista (letra baixada ou feita à mão) não é sobrescrito.
        let want_lrc = !folder.join(format!("{stem}.lrc")).exists();
        self.run_whisper(input, lang, translate, &stem, want_lrc).await?;

        let out = folder.join(format!("{}.txt", stem));
        if out.exists() {
            Ok(out)
        } else {
            find_output(&folder, &stem).ok_or_else(|| "Transcrição não encontrada.".into())
        }
    }

    /// Transcreve e devolve o LRC (com tempos) sem gravar nada ao lado da música:
    /// quem decide o que fica é o usuário, depois de revisar.
    pub async fn transcribe_lrc(
        &self,
        input: &str,
        lang: &str,
        translate: bool,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let folder = PathBuf::from(input)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let draft = format!(".volumen-rascunho-{}", std::process::id());
        let result = self.run_whisper(input, lang, translate, &draft, true).await;
        let lrc_path = folder.join(format!("{draft}.lrc"));
        let text = std::fs::read_to_string(&lrc_path);
        for ext in ["lrc", "txt"] {
            let _ = std::fs::remove_file(folder.join(format!("{draft}.{ext}")));
        }
        result?;
        text.map_err(|_| "O Whisper não gerou a transcrição com tempos.".into())
    }

    /// Roda o Whisper gravando `<pasta do áudio>/<out_name>.txt` (e `.lrc`, se pedido).
    async fn run_whisper(
        &self,
        input: &str,
        lang: &str,
        translate: bool,
        out_name: &str,
        want_lrc: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (exe, model) = self.ensure_whisper().await?;

        let input_path = PathBuf::from(input);
        let folder = input_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = input_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "audio".to_string());

        let wav = folder.join(format!("{}.whisper.wav", stem));
        let mut conv = tokio::process::Command::new(&self.ffmpeg_path);
        conv.arg("-y")
            .arg("-i")
            .arg(&input_path)
            .arg("-ar")
            .arg("16000")
            .arg("-ac")
            .arg("1")
            .arg("-c:a")
            .arg("pcm_s16le")
            .arg(&wav);
        #[cfg(windows)]
        conv.creation_flags(0x08000000);
        let conv_res = conv.output().await?;
        if !conv_res.status.success() {
            let stderr = String::from_utf8_lossy(&conv_res.stderr);
            let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
            return Err(format!("ffmpeg falhou ao preparar o áudio: {}", last).into());
        }

        let out_base = folder.join(out_name);
        let mut cmd = tokio::process::Command::new(&exe);
        if let Some(exe_dir) = exe.parent() {
            cmd.current_dir(exe_dir);
        }
        cmd.arg("-m")
            .arg(&model)
            .arg("-f")
            .arg(&wav)
            .arg("-otxt")
            .arg("-of")
            .arg(&out_base)
            .arg("-l")
            .arg(if lang.trim().is_empty() { "auto" } else { lang.trim() });
        if translate {
            cmd.arg("-tr");
        }
        if want_lrc {
            cmd.arg("-olrc");
        }
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let result = cmd.output().await?;
        let _ = std::fs::remove_file(&wav);
        if !result.status.success() {
            let stderr = String::from_utf8_lossy(&result.stderr);
            let stdout = String::from_utf8_lossy(&result.stdout);
            let combined = format!("{}\n{}", stderr, stdout);
            let last = combined
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| {
                    format!(
                        "o binário não iniciou (código {:?}). Tente novamente; pode faltar uma DLL do whisper.cpp.",
                        result.status.code()
                    )
                });
            crate::applog::error(&format!("whisper falhou: {}", last));
            return Err(format!("Whisper falhou: {}", last).into());
        }
        Ok(())
    }

    async fn ensure_whisper(&self) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
        let dir = self.libs_dir.join("whisper");
        std::fs::create_dir_all(&dir)?;
        let model = dir.join("ggml-base.bin");

        if find_whisper_exe(&dir).is_none() {
            #[cfg(windows)]
            {
                crate::applog::info("baixando whisper.cpp (binário)");
                let bytes = reqwest::get(WHISPER_ZIP).await?.error_for_status()?.bytes().await?;
                if !matches_sha256(&bytes, WHISPER_ZIP_SHA256) {
                    return Err("o download do Whisper veio diferente do esperado e foi descartado.".into());
                }
                let dir2 = dir.clone();
                tokio::task::spawn_blocking(move || -> Result<(), String> {
                    let reader = std::io::Cursor::new(bytes.as_ref());
                    let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
                    for i in 0..archive.len() {
                        let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
                        let outpath = match f.enclosed_name() {
                            Some(p) => dir2.join(p),
                            None => continue,
                        };
                        if f.is_dir() {
                            std::fs::create_dir_all(&outpath).ok();
                        } else {
                            if let Some(p) = outpath.parent() {
                                std::fs::create_dir_all(p).ok();
                            }
                            let mut out = std::fs::File::create(&outpath).map_err(|e| e.to_string())?;
                            std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
                        }
                    }
                    Ok(())
                })
                .await
                .map_err(|e| e.to_string())??;
            }
            #[cfg(not(windows))]
            {
                return Err("Transcrição automática disponível apenas no Windows por enquanto.".into());
            }
        }

        let exe = find_whisper_exe(&dir)
            .ok_or("binário do whisper.cpp não encontrado após o download")?;

        let model_ok = std::fs::metadata(&model)
            .map(|m| m.len() > 1_000_000)
            .unwrap_or(false);
        if !model_ok {
            let _ = std::fs::remove_file(&model);
            crate::applog::info("baixando modelo do whisper (ggml-base)");
            let url =
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin?download=true";
            let bytes = reqwest::get(url).await?.error_for_status()?.bytes().await?;
            if bytes.len() < 1_000_000 {
                return Err("download do modelo do Whisper falhou (arquivo muito pequeno).".into());
            }
            let model2 = model.clone();
            tokio::task::spawn_blocking(move || crate::paths::write_atomic(&model2, &bytes))
                .await
                .map_err(|e| e.to_string())??;
        }

        Ok((exe, model))
    }
}

pub(super) fn find_whisper_exe(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe", "main.exe"]
    } else {
        &["whisper-cli", "main"]
    };
    for name in names {
        if let Some(found) = find_named(dir, name, 3) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_only_accepted_with_the_published_checksum() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(matches_sha256(b"abc", abc));
        assert!(!matches_sha256(b"abd", abc));
    }
}
