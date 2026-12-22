//! Download do clipe de uma música, fora da fila e do histórico: é um anexo da
//! faixa, não um item que a pessoa baixou para guardar.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use super::download::apply_youtube_player_fallback;
use super::ytdlp_util::{friendly_error, is_http_403};
use super::{DownloadEngine, kill_tree, wait_for_stop};

const MARK: &str = "CLIPE";
/// O vídeo é quase todo o tamanho; o áudio vem depois, num segundo arquivo.
const VIDEO_SHARE: f32 = 0.92;

impl DownloadEngine {
    /// Baixa o vídeo em até 720p para `dir` e devolve o arquivo. Já baixado, só devolve.
    pub async fn fetch_clip(
        &self,
        id: &str,
        dir: &Path,
        stop: Arc<AtomicBool>,
        progress: impl Fn(f32) + Send + Sync,
    ) -> Result<PathBuf, String> {
        // Vira nome de arquivo: nada além do alfabeto dos ids do YouTube.
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("Vídeo indisponível.".into());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        if let Some(done) = finished(dir, id) {
            return Ok(done);
        }
        let mut result = self.run_clip(id, dir, false, &stop, &progress).await;
        if result.as_ref().is_err_and(|e| is_http_403(e)) && !stop.load(Ordering::Relaxed) {
            result = self.run_clip(id, dir, true, &stop, &progress).await;
        }
        let out = result.and_then(|()| finished(dir, id).ok_or_else(|| "Vídeo indisponível.".into()));
        if out.is_err() {
            discard(dir, id).await;
        }
        out.map_err(|e| friendly_error(&e))
    }

    async fn run_clip(
        &self,
        id: &str,
        dir: &Path,
        fallback: bool,
        stop: &Arc<AtomicBool>,
        progress: &(impl Fn(f32) + Send + Sync),
    ) -> Result<(), String> {
        let url = format!("https://www.youtube.com/watch?v={id}");
        let mut cmd = self.ytdlp_command();
        cmd.args(["--no-warnings", "--no-playlist", "--no-mtime", "--newline"]);
        // H.264 em até 720p/30: é o que o player mostra, e o mais leve de decodificar.
        cmd.args(["-f", "bv*+ba/b", "-S", "res:720,fps:30,vcodec:h264,acodec:aac"]);
        cmd.args(["--merge-output-format", "mp4/mkv", "--progress-template"]);
        cmd.arg(format!(
            "download:{MARK} %(info.vcodec)s %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s"
        ));
        cmd.arg("--ffmpeg-location").arg(&self.ffmpeg_path);
        cmd.arg("-o").arg(dir.join(format!("{id}.%(ext)s")));
        if fallback {
            apply_youtube_player_fallback(&mut cmd, &url);
        }
        cmd.arg("--").arg(&url);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        let pid = child.id();
        self.clip_pids.lock().unwrap().extend(pid);
        let stdout = child.stdout.take().ok_or("yt-dlp sem saída")?;
        let mut stderr = child.stderr.take().ok_or("yt-dlp sem saída")?;
        let errors = tokio::spawn(async move {
            let mut buf = Vec::new();
            stderr.read_to_end(&mut buf).await.ok();
            String::from_utf8_lossy(&buf).into_owned()
        });

        let stop = Some(stop.clone());
        let mut lines = BufReader::new(stdout).lines();
        let mut best = 0.0f32;
        let status = loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(l)) => {
                        // Nunca anda para trás, nem quando a estimativa muda.
                        if let Some(f) = fraction(&l).filter(|f| *f > best) {
                            best = f;
                            progress(f);
                        }
                    }
                    _ => break child.wait().await.map_err(|e| e.to_string()),
                },
                () = wait_for_stop(&stop) => {
                    if let Some(pid) = pid {
                        tokio::task::spawn_blocking(move || kill_tree(pid)).await.ok();
                    }
                    child.wait().await.ok();
                    break Err("cancelado".into());
                }
            }
        };
        self.clip_pids.lock().unwrap().retain(|p| Some(*p) != pid);
        if status?.success() {
            return Ok(());
        }
        Err(errors.await.unwrap_or_default())
    }

    /// Ao fechar o app. Separado dos downloads da pessoa: cancelar um não mexe no outro.
    pub fn kill_clips(&self) {
        let pids: Vec<u32> = std::mem::take(&mut *self.clip_pids.lock().unwrap());
        pids.into_iter().for_each(kill_tree);
    }
}

fn fraction(line: &str) -> Option<f32> {
    let mut parts = line.trim().strip_prefix(MARK)?.split_whitespace();
    let vcodec = parts.next()?;
    let done: f32 = parts.next()?.parse().ok()?;
    // O total exato vem como "NA" em fluxos em fragmentos: aí vale a estimativa.
    let total = parts.filter_map(|p| p.parse::<f32>().ok()).find(|t| *t > 0.0)?;
    let f = (done / total).clamp(0.0, 1.0);
    Some(if vcodec == "none" { VIDEO_SHARE + f * (1.0 - VIDEO_SHARE) } else { f * VIDEO_SHARE })
}

/// O arquivo pronto. Os parciais têm outros nomes: `id.f136.mp4`, `id.mp4.part`.
fn finished(dir: &Path, id: &str) -> Option<PathBuf> {
    ["mp4", "mkv", "webm"].iter().map(|e| dir.join(format!("{id}.{e}"))).find(|p| p.is_file())
}

/// Apaga o que um download interrompido deixou. No Windows o processo morto ainda
/// segura o arquivo por um instante.
async fn discard(dir: &Path, id: &str) {
    let prefix = format!("{id}.");
    for _ in 0..10 {
        let left: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .map(|e| e.path())
            .collect();
        if left.iter().filter(|p| std::fs::remove_file(p).is_err()).count() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_covers_video_then_audio() {
        let f = |s: &str| fraction(s);
        assert_eq!(f("CLIPE avc1.4d401f 50 100 NA"), Some(0.46));
        assert_eq!(f("CLIPE avc1.4d401f 50 NA 100.0"), Some(0.46));
        assert!((f("CLIPE none 100 100 NA").unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(f("CLIPE avc1 50 NA NA"), None);
        assert_eq!(f("[Merger] Merging formats"), None);
    }

    #[tokio::test]
    async fn partial_files_are_not_the_clip_and_are_discarded() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["abc.f136.mp4", "abc.mp4.part", "abcd.mp4"] {
            std::fs::write(dir.path().join(n), "x").unwrap();
        }
        assert_eq!(finished(dir.path(), "abc"), None);
        discard(dir.path(), "abc").await;
        assert_eq!(finished(dir.path(), "abcd"), Some(dir.path().join("abcd.mp4")));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
