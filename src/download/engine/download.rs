use std::path::{Path, PathBuf};
use std::time::Duration;


use super::fs_utils::{
    binary_path, cleanup_partials, concat_frag_groups, find_output, frag_bytes, part_bytes,
};
use super::models::{format_duration, DownloadOptions, FormatRow, Progress, Stage, VideoPreview};
use super::net::download_thumbnail;
use super::ytdlp_util::{
    friendly_error, is_http_403, is_youtube_url, looks_like_url, parse_ytdlp_eta,
    parse_ytdlp_percent, parse_ytdlp_size, parse_ytdlp_speed, stage_from_ytdlp_line,
    ytdlp_error,
};
use super::{kill_tree, wait_for_stop, DownloadEngine};

/// Fallback SABR/PO-token: o client padrão do YouTube devolve 403; android/tv
/// costumam passar. Só entra nas tentativas seguintes a um 403.
const YOUTUBE_PLAYER_CLIENT_FALLBACK: &str = "youtube:player_client=default,android,tv";

pub(super) fn apply_youtube_player_fallback(cmd: &mut tokio::process::Command, url: &str) {
    if is_youtube_url(url) {
        cmd.arg("--extractor-args").arg(YOUTUBE_PLAYER_CLIENT_FALLBACK);
    }
}

impl DownloadEngine {
    pub async fn resolve_source(&self, url: &str) -> String {
        let u = url.trim();
        if u.contains("spotify.com/track") {
            // URL da faixa vai como parâmetro codificado: "?si=..." do link de
            // compartilhamento não pode vazar como parâmetro do próprio oEmbed.
            let api = reqwest::Url::parse_with_params("https://open.spotify.com/oembed", &[("url", u)]);
            if let Ok(resp) = match api {
                Ok(api) => reqwest::get(api).await,
                Err(_) => return u.to_string(),
            } {
                if let Ok(text) = resp.text().await {
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(title) = json.get("title").and_then(|t| t.as_str()) {
                            if !title.trim().is_empty() {
                                return format!("ytsearch1:{}", title.trim());
                            }
                        }
                    }
                }
            }
        }
        u.to_string()
    }

    pub async fn fetch_info(
        &self,
        url: &str,
    ) -> Result<String, Box<dyn std::error::Error>> {
        if let Some(img) = self.direct_image(url).await {
            return Ok(img.title);
        }
        self.ytdlp_title(url).await
    }

    pub async fn fetch_preview(
        &self,
        url: &str,
    ) -> Result<VideoPreview, Box<dyn std::error::Error>> {
        if let Some(cached) = self.preview_cache.lock().unwrap().get(url).cloned() {
            return Ok(cached);
        }
        if let Some(img) = self.direct_image(url).await {
            return Ok(VideoPreview {
                title: img.title,
                est_size_video: Some(img.bytes.len() as i64),
                thumbnail: super::net::thumbnail_from(&img.bytes),
                image: Some(img.ext),
                ..Default::default()
            });
        }
        // Sempre pela invocação própria do yt-dlp: `ytdlp_preview` usa
        // `cmd.output()`, que drena stdout/stderr concorrentemente. Antes o
        // YouTube ia por `Downloader::fetch_video_infos` (crate yt-dlp), que foi
        // observado pendurar — o processo yt-dlp não retornava e a UI ficava
        // presa em "Buscando informações do link...". O download em si já usava
        // a invocação própria (`ytdlp_download`); isto unifica a busca de info.
        let preview = self.ytdlp_preview(url).await?;
        self.preview_cache
            .lock()
            .unwrap()
            .insert(url.to_string(), preview.clone());
        Ok(preview)
    }

    pub async fn fetch_and_download<F>(
        &self,
        url: &str,
        output_path: &str,
        opts: DownloadOptions,
        on_progress: F,
    ) -> Result<PathBuf, Box<dyn std::error::Error>>
    where
        F: Fn(Progress) + Send + Sync + 'static,
    {
        if !looks_like_url(url) {
            return Err("URL inválida. Cole um link válido (ex.: https://...)".into());
        }
        let mut out = PathBuf::from(output_path);
        out.set_extension(&opts.format);
        if opts.is_audio {
            return self.ytdlp_download(url, &out, &opts, &on_progress).await;
        }

        // Imagem fica como veio: é o arquivo original que a pessoa quer.
        let giphy = super::images::giphy_original(url).filter(|_| opts.format == "gif");
        if let Some(img) = self.direct_image(giphy.as_deref().unwrap_or(url)).await {
            return Ok(super::images::save_image(&img, &out)?);
        }

        let source = video_source_path(&out);
        let source = self.ytdlp_download(url, &source, &opts, &on_progress).await?;

        // Preferência: remux rápido se codecs já batem; re-encode só se preciso.
        // O estágio (Finalizing vs Transcoding) vem do finalize.
        let on_tc = |pr: Progress| {
            on_progress(Progress {
                fraction: pr.fraction,
                stage: pr.stage,
                speed_bps: 0.0,
                eta_secs: pr.eta_secs,
                downloaded_bytes: 0,
            });
        };
        let transcode = if opts.format == "gif" {
            self.transcode_media(&source, &out, &opts.gif, Some(&on_tc)).await
        } else {
            self.transcode_video_profile(&source, &out, &opts.format, Some(&on_tc)).await
        };
        match transcode {
            Ok(()) => {
                move_subtitle_sidecars(&source, &out);
                let _ = std::fs::remove_file(&source);
                Ok(out)
            }
            Err(error) => {
                let _ = std::fs::remove_file(&source);
                remove_subtitle_sidecars(&source);
                Err(error)
            }
        }
    }

    pub(super) fn ytdlp_path(&self) -> PathBuf {
        binary_path(&self.libs_dir, "yt-dlp")
    }

    /// Roda um comando de metadados do yt-dlp. Num 403, faz um retry único com
    /// `player_client` alternativo (YouTube) e devolve `friendly_error` em vez
    /// do stderr cru.
    async fn ytdlp_metadata(
        &self,
        url: &str,
        args: &[&str],
    ) -> Result<std::process::Output, Box<dyn std::error::Error>> {
        let run = |fallback: bool| {
            let mut cmd = self.ytdlp_command();
            cmd.args(args);
            if fallback {
                apply_youtube_player_fallback(&mut cmd, url);
            }
            cmd.arg(url);
            #[cfg(windows)]
            cmd.creation_flags(0x08000000);
            cmd
        };

        let output = run(false).output().await?;
        if output.status.success() {
            return Ok(output);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if is_http_403(&stderr) {
            if is_youtube_url(url) {
                let retry = run(true).output().await?;
                if retry.status.success() {
                    return Ok(retry);
                }
                return Err(friendly_error(&String::from_utf8_lossy(&retry.stderr)).into());
            }
            return Err(friendly_error(&stderr).into());
        }
        Err(ytdlp_error(&output.stderr).into())
    }

    async fn ytdlp_title(&self, url: &str) -> Result<String, Box<dyn std::error::Error>> {
        let output = self
            .ytdlp_metadata(
                url,
                &[
                    "--no-warnings",
                    "--skip-download",
                    "--no-playlist",
                    "--print",
                    "%(title)s",
                ],
            )
            .await?;
        let title = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if title.is_empty() {
            Ok("download".to_string())
        } else {
            Ok(title)
        }
    }

    async fn ytdlp_preview(&self, url: &str) -> Result<VideoPreview, Box<dyn std::error::Error>> {
        let output = self
            .ytdlp_metadata(
                url,
                &[
                    "--no-warnings",
                    "--skip-download",
                    "--no-playlist",
                    "--dump-single-json",
                ],
            )
            .await?;

        let json: YtJson = serde_json::from_slice(&output.stdout)?;

        let mut resolutions: Vec<u32> = json
            .formats
            .iter()
            .filter_map(|f| f.height)
            .filter(|h| *h > 0)
            .collect();
        resolutions.sort_unstable();
        resolutions.dedup();
        resolutions.reverse();

        let est = json
            .formats
            .iter()
            .filter_map(|f| f.filesize.or(f.filesize_approx))
            .max();

        let channel = json.channel.or(json.uploader).unwrap_or_default();
        let duration = json
            .duration
            .map(|d| format_duration(d as i64))
            .unwrap_or_default();
        let thumbnail = match &json.thumbnail {
            Some(url) => download_thumbnail(url).await,
            None => None,
        };

        let is_live = json.is_live || json.live_status.as_deref() == Some("is_live");
        Ok(VideoPreview {
            title: json.title.unwrap_or_else(|| "download".to_string()),
            channel,
            duration,
            resolutions,
            est_size_video: est,
            est_size_audio: est,
            thumbnail,
            is_live,
            image: None,
        })
    }

    async fn ytdlp_download<F>(
        &self,
        url: &str,
        out: &Path,
        opts: &DownloadOptions,
        on_progress: &F,
    ) -> Result<PathBuf, Box<dyn std::error::Error>>
    where
        F: Fn(Progress) + Send + Sync,
    {
        use std::process::Stdio;
        use tokio::io::AsyncBufReadExt;

        let folder = out.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        let stem = out
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());
        let template = folder.join(format!("{}.%(ext)s", stem));
        // Video downloads always merge their source streams into a temporary
        // Matroska file. The requested extension is applied later by the
        // profile transcode, which is what guarantees codecs as well.
        let final_ext = out
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(&opts.format)
            .to_string();

        crate::applog::info(&format!(
            "download: url={} format={} audio={} quality={} max_height={:?} rate={:?} frags={} clip={:?}",
            url,
            opts.format,
            opts.is_audio,
            opts.quality,
            opts.max_height,
            opts.rate_limit,
            opts.concurrent_fragments,
            opts.clip,
        ));

        const MAX_ATTEMPTS: u32 = 2;
        // Watchdog de estagnação: se os .part não crescerem pelo menos
        // STALL_MIN_GROWTH dentro de STALL_WINDOW, a tentativa é abortada.
        // Sem isso, uma fonte que estrangula a conexão a conta-gotas (ex.: X/
        // Twitter com mídia bloqueada) deixa o yt-dlp pendurado para sempre.
        const STALL_WINDOW: Duration = Duration::from_secs(180);
        const STALL_MIN_GROWTH: u64 = 256 * 1024;
        let mut last_err = String::new();
        let mut last_stalled = false;
        // 403 (SABR/PO-token) ganha uma tentativa extra + update do yt-dlp
        // (fora do gate semanal) e fallback de player_client no YouTube.
        let mut max_attempts = MAX_ATTEMPTS;
        let mut updated_for_403 = false;
        let mut use_player_client_fallback = false;

        let mut attempt = 0u32;
        while attempt < max_attempts {
            let mut cmd = self.ytdlp_command();
            cmd.arg("--no-warnings")
                .arg("--no-playlist")
                .arg("--newline")
                .arg("--continue")
                .arg("--retries")
                .arg("10")
                .arg("--fragment-retries")
                .arg("10")
                .arg("--ffmpeg-location")
                .arg(&self.ffmpeg_path)
                .arg("--embed-metadata")
                .arg("-o")
                .arg(&template);

            if opts.concurrent_fragments > 1 {
                cmd.arg("--concurrent-fragments")
                    .arg(opts.concurrent_fragments.to_string());
            }
            if let Some(rl) = &opts.rate_limit {
                if !rl.trim().is_empty() {
                    cmd.arg("--limit-rate").arg(rl.trim());
                }
            }
            if opts.live_from_start {
                cmd.arg("--live-from-start");
            }
            if opts.is_live {
                // Contêiner MPEG-TS: tolera parada/kill sem corromper (sem moov),
                // permitindo remuxar o que já foi gravado.
                cmd.arg("--hls-use-mpegts");
            }

            if let Some((start, end)) = &opts.clip {
                let start = start.trim();
                let end = end.trim();
                if !start.is_empty() || !end.is_empty() {
                    let section = format!(
                        "*{}-{}",
                        if start.is_empty() { "0" } else { start },
                        if end.is_empty() { "inf" } else { end },
                    );
                    cmd.arg("--download-sections")
                        .arg(section)
                        .arg("--force-keyframes-at-cuts");
                }
            }

            if opts.is_audio {
                let audio_format = if opts.format == "ogg" { "vorbis" } else { &opts.format };
                cmd.arg("-x")
                    .arg("--audio-format")
                    .arg(audio_format)
                    .arg("--audio-quality")
                    .arg("0")
                    .arg("--embed-thumbnail")
                    .arg("--convert-thumbnails")
                    .arg("jpg");
            } else {
                // Preferir codecs do perfil na origem: evita re-encode lento depois.
                // mp4→H.264+AAC, webm→VP9+Opus, mkv→AV1 quando existir.
                let selector = match opts.format.as_str() {
                    "mp4" => {
                        "bv*[vcodec^=avc1]+ba[acodec^=mp4a]/bv*[vcodec^=avc]+ba[acodec^=mp4a]/b[ext=mp4]/bv*+ba/b"
                    }
                    "webm" => {
                        "bv*[vcodec^=vp9]+ba[acodec^=opus]/bv*[vcodec^=vp09]+ba/b[ext=webm]/bv*+ba/b"
                    }
                    "mkv" => "bv*[vcodec^=av01]+ba/bv*[vcodec^=av1]+ba/bv*+ba/b",
                    _ => "bv*+ba/b",
                };
                cmd.arg("-f")
                    .arg(selector)
                    .arg("--merge-output-format")
                    .arg(&final_ext);

                if let Some(h) = opts.max_height {
                    cmd.arg("-S").arg(format!("res:{}", h));
                } else {
                    match opts.quality.as_str() {
                        "medium" => {
                            cmd.arg("-S").arg("res:720");
                        }
                        "high" => {
                            cmd.arg("-S").arg("res:1080");
                        }
                        // GIF grande não serve para nada; baixar 4K para isso, menos.
                        _ if opts.format == "gif" => {
                            cmd.arg("-S").arg("res:720");
                        }
                        _ => {}
                    }
                }

                // Legendas em live falham (fragmentos de .vtt inexistentes) e abortam
                // a gravação — só baixamos legendas em vídeos normais.
                if !opts.is_live {
                    if let Some(langs) = &opts.subtitle_langs {
                        if !langs.trim().is_empty() {
                            cmd.arg("--write-subs")
                                .arg("--write-auto-subs")
                                .arg("--sub-langs")
                                .arg(langs)
                                .arg("--convert-subs")
                                .arg("srt");
                        }
                    }
                }
            }
            if super::images::giphy_original(url).is_some() {
                // Com o Accept padrão do yt-dlp, o Giphy devolve uma página.
                cmd.arg("--add-headers").arg("Accept:*/*");
            }
            if use_player_client_fallback {
                apply_youtube_player_fallback(&mut cmd, url);
            }
            cmd.arg(url);
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
            cmd.kill_on_drop(true);

            #[cfg(windows)]
            cmd.creation_flags(0x08000000);

            // No Unix, o yt-dlp vira líder do próprio process group: assim o
            // kill_tree consegue matar o grupo inteiro (yt-dlp + ffmpeg filho),
            // como o taskkill /T faz no Windows.
            #[cfg(unix)]
            cmd.process_group(0);

            let mut child = cmd.spawn()?;
            let child_pid = child.id();
            if let Some(pid) = child_pid {
                self.dl_pids.lock().unwrap().push(pid);
            }
            let stdout = child.stdout.take().ok_or("falha ao capturar saída do yt-dlp")?;
            let stderr = child.stderr.take().ok_or("falha ao capturar erros do yt-dlp")?;

            let stderr_task = tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                let mut buf = String::new();
                let mut reader = tokio::io::BufReader::new(stderr);
                let _ = reader.read_to_string(&mut buf).await;
                buf
            });

            {
                let mut n = self.net.lock().unwrap();
                n.current = 0.0;
                n.history.clear();
            }
            let mut lines = tokio::io::BufReader::new(stdout).lines();
            let (mut last_frac, mut last_speed, mut last_eta, mut last_bytes) =
                (0.0f64, 0.0f64, 0u64, 0u64);
            let mut last_stage = Stage::Downloading;
            let stop = opts.stop.clone();
            let mut stopped = false;
            let mut stalled = false;
            let mut stall_mark = 0u64;
            let mut stall_at = std::time::Instant::now();
            // Em live, o yt-dlp entrega ao ffmpeg (progresso vai pro stderr, não pra
            // cá) — então lemos o tamanho direto dos .part no disco, num tick.
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    line = lines.next_line() => {
                        let Ok(Some(line)) = line else { break };
                        let mut changed = false;
                        if let Some(st) = stage_from_ytdlp_line(&line) {
                            if st != last_stage {
                                last_stage = st;
                                changed = true;
                            }
                        }
                        if let Some(p) = parse_ytdlp_percent(&line) {
                            last_frac = p;
                            changed = true;
                        }
                        if let Some(spd) = parse_ytdlp_speed(&line) {
                            last_speed = spd;
                            changed = true;
                            let mut n = self.net.lock().unwrap();
                            n.current = spd as f32;
                            n.history.push(spd as f32);
                            if n.history.len() > 160 {
                                n.history.remove(0);
                            }
                        }
                        if let Some(eta) = parse_ytdlp_eta(&line) {
                            last_eta = eta;
                            changed = true;
                        }
                        if let Some(sz) = parse_ytdlp_size(&line) {
                            last_bytes = sz;
                            changed = true;
                        }
                        if changed {
                            // Em pós-processamento não há transferência: zera
                            // velocidade para a UI não mostrar "0 B/s" mentiroso
                            // junto com a barra de 100%.
                            let (speed, bytes) = if last_stage == Stage::Downloading {
                                (last_speed, last_bytes)
                            } else {
                                (0.0, last_bytes)
                            };
                            on_progress(Progress {
                                fraction: last_frac,
                                speed_bps: speed,
                                eta_secs: last_eta,
                                downloaded_bytes: bytes,
                                stage: last_stage,
                            });
                        }
                    }
                    _ = tick.tick() => {
                        let bytes = part_bytes(&folder, &stem);
                        // Watchdog: não vale para lives (pausas do streamer são
                        // normais) nem para o pós-processamento (com o download
                        // completo, os bytes param de crescer enquanto o ffmpeg
                        // faz merge/extração).
                        if opts.is_live || last_frac >= 0.99 || last_stage != Stage::Downloading
                            || bytes >= stall_mark + STALL_MIN_GROWTH
                        {
                            stall_mark = stall_mark.max(bytes);
                            stall_at = std::time::Instant::now();
                        } else if stall_at.elapsed() >= STALL_WINDOW {
                            stalled = true;
                            // Mata a árvore (yt-dlp + ffmpeg filho) como no cancelamento.
                            if let Some(pid) = child_pid {
                                kill_tree(pid);
                            }
                            let _ = child.start_kill();
                            break;
                        }
                        if bytes != last_bytes && last_stage == Stage::Downloading {
                            let delta = bytes.saturating_sub(last_bytes) as f64 / 0.5;
                            last_bytes = bytes;
                            last_speed = delta;
                            {
                                let mut n = self.net.lock().unwrap();
                                n.current = delta as f32;
                                n.history.push(delta as f32);
                                if n.history.len() > 160 {
                                    n.history.remove(0);
                                }
                            }
                            on_progress(Progress {
                                fraction: last_frac,
                                speed_bps: last_speed,
                                eta_secs: last_eta,
                                downloaded_bytes: last_bytes,
                                stage: last_stage,
                            });
                        }
                    }
                    _ = wait_for_stop(&stop) => {
                        stopped = true;
                        // Mata a árvore (yt-dlp + ffmpeg filho), senão o ffmpeg fica órfão.
                        if let Some(pid) = child_pid {
                            kill_tree(pid);
                        }
                        let _ = child.start_kill();
                        break;
                    }
                }
            }
            {
                self.net.lock().unwrap().current = 0.0;
            }
            if let Some(pid) = child_pid {
                self.dl_pids.lock().unwrap().retain(|p| *p != pid);
            }

            // Parada graciosa de gravação: mata o yt-dlp e remuxa o que já baixou.
            if stopped {
                let _ = child.wait().await;
                if let Some(p) = self.finalize_live_partials(&folder, &stem, &final_ext).await {
                    on_progress(Progress {
                        fraction: 1.0,
                        stage: Stage::Finalizing,
                        ..Default::default()
                    });
                    return Ok(p);
                }
                return Err("Nada foi gravado antes de parar.".into());
            }

            let status = child.wait().await?;
            let stderr_text = stderr_task.await.unwrap_or_default();

            if status.success() {
                on_progress(Progress {
                    fraction: 1.0,
                    stage: last_stage,
                    downloaded_bytes: last_bytes,
                    ..Default::default()
                });
                let expected = folder.join(format!("{}.{}", stem, final_ext));
                let result = if expected.exists() {
                    Some(expected)
                } else {
                    find_output(&folder, &stem)
                };
                return result.ok_or_else(|| {
                    format!("Arquivo de saída não encontrado para \"{}\"", stem).into()
                });
            }

            last_err = stderr_text;
            last_stalled = stalled;
            if stalled {
                crate::applog::error(&format!(
                    "download estagnou (sem crescimento por {}s) — tentativa {} abortada",
                    STALL_WINDOW.as_secs(),
                    attempt + 1
                ));
            } else {
                crate::applog::error(&format!("download falhou (tentativa {}): {}", attempt + 1, last_err.lines().last().unwrap_or("")));
            }

            // Live que caiu no meio da gravação: em vez de re-tentar (e arriscar
            // sobrescrever horas já gravadas), finaliza o que está no disco.
            if opts.is_live && part_bytes(&folder, &stem) > 0 {
                if let Some(p) = self.finalize_live_partials(&folder, &stem, &final_ext).await {
                    crate::applog::info("live caiu; gravação parcial finalizada");
                    on_progress(Progress {
                        fraction: 1.0,
                        stage: Stage::Finalizing,
                        ..Default::default()
                    });
                    return Ok(p);
                }
            }

            if is_http_403(&last_err) {
                if !updated_for_403 {
                    updated_for_403 = true;
                    crate::applog::info("yt-dlp: atualização disparada por erro 403");
                    match self.update_ytdlp().await {
                        Ok(_) => crate::applog::info("yt-dlp atualizado após 403"),
                        Err(e) => crate::applog::error(&format!(
                            "falha ao atualizar yt-dlp após 403: {e}"
                        )),
                    }
                }
                use_player_client_fallback = true;
                if max_attempts == MAX_ATTEMPTS {
                    max_attempts = MAX_ATTEMPTS + 1;
                }
            }

            if attempt + 1 < max_attempts {
                tokio::time::sleep(Duration::from_secs(2 * (attempt as u64 + 1))).await;
            }
            attempt += 1;
        }

        cleanup_partials(&folder, &stem);
        if last_stalled {
            return Err("O download estagnou: nenhum dado novo por 3 minutos. \
                        A fonte pode estar limitando ou bloqueando a conexão — \
                        tente novamente mais tarde ou em outra qualidade."
                .into());
        }
        Err(friendly_error(&last_err).into())
    }

    /// Metadados de playlist/álbum do Spotify via embed público (sem credenciais).
    /// Devolve pares `(ytsearch1:Artista - Faixa, "Artista - Faixa")`.
    pub async fn fetch_spotify_playlist(
        &self,
        id: &str,
    ) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
        let (kind, raw_id) = if let Some(album) = id.strip_prefix("album:") {
            ("album", album)
        } else {
            ("playlist", id)
        };
        let url = format!("https://open.spotify.com/embed/{}/{}", kind, raw_id);
        // User-Agent de navegador: sem ele o embed às vezes devolve shell vazio
        // ou HTML sem o JSON de faixas.
        let resp = reqwest::Client::new()
            .get(&url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(format!(
                "Spotify embed retornou HTTP {} para {}",
                resp.status(),
                url
            )
            .into());
        }
        let html = resp.text().await?;
        let items = parse_spotify_embed_tracks(&html);
        if items.is_empty() {
            return Err(
                "Nenhuma faixa encontrada no embed do Spotify (playlist vazia ou página mudou)."
                    .into(),
            );
        }
        Ok(items)
    }

    pub async fn fetch_playlist(
        &self,
        playlist_id: &str,
    ) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
        // Invocação própria do yt-dlp, drenada via `cmd.output()`. `--flat-playlist`
        // apenas enumera os itens (id/título) sem buscar a info completa de cada
        // vídeo — rápido. Antes usava `youtube_extractor().fetch_playlist_paginated`
        // do crate yt-dlp, que podia pendurar/falhar silenciosamente, deixando a
        // fila sem itens. `--print "%(id)s|%(title)s"` dá uma linha por item; o id
        // (11 chars, sem `|`) fica antes do primeiro `|`, então split_once basta.
        let url = format!("https://www.youtube.com/playlist?list={}", playlist_id);
        let mut cmd = self.ytdlp_command();
        cmd.arg("--no-warnings")
            .arg("--flat-playlist")
            .arg("--print")
            .arg("%(id)s|%(title)s")
            .arg(&url);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let output = cmd.output().await?;
        if !output.status.success() {
            return Err(ytdlp_error(&output.stderr).into());
        }

        let text = String::from_utf8_lossy(&output.stdout);
        let items = text
            .lines()
            .filter_map(|line| {
                let (id, title) = line.split_once('|')?;
                let id = id.trim();
                if id.is_empty() || id == "NA" {
                    return None;
                }
                let url = format!("https://www.youtube.com/watch?v={}", id);
                Some((url, title.trim().to_string()))
            })
            .collect();
        Ok(items)
    }

    /// Atualiza o yt-dlp para o release mais recente. O executável atual só é
    /// substituído depois que o novo foi baixado e verificado.
    pub async fn update_ytdlp(&self) -> Result<(), Box<dyn std::error::Error>> {
        let changed = super::binaries::update_ytdlp(&self.libs_dir)
            .await
            .map_err(|e| e.to_string())?;
        crate::applog::info(if changed { "yt-dlp atualizado" } else { "yt-dlp já está na última versão" });
        Ok(())
    }

    /// Finaliza uma gravação de live interrompida: remuxa os `.part` de vídeo/áudio
    /// já baixados em um arquivo tocável e limpa os temporários.
    async fn finalize_live_partials(
        &self,
        folder: &Path,
        stem: &str,
        ext: &str,
    ) -> Option<PathBuf> {
        // Lista os .part principais (vídeo/áudio), ignorando fragmentos -Frag.
        let all_parts: Vec<(String, PathBuf)> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter_map(|p| {
                let n = p.file_name()?.to_str()?.to_string();
                if n.ends_with(".part") && !n.contains("-Frag") {
                    Some((n, p))
                } else {
                    None
                }
            })
            .collect();

        // Casa por prefixo do stem; se não achar, cai para o prefixo curto (sanitização
        // do yt-dlp pode divergir um pouco do nome esperado).
        let prefix = format!("{}.", stem);
        let short: String = stem.chars().take(24).collect();
        let mut parts: Vec<PathBuf> = all_parts
            .iter()
            .filter(|(n, _)| n.starts_with(&prefix) || n.starts_with(stem))
            .map(|(_, p)| p.clone())
            .collect();
        if parts.is_empty() {
            parts = all_parts
                .iter()
                .filter(|(n, _)| n.starts_with(&short))
                .map(|(_, p)| p.clone())
                .collect();
        }

        crate::applog::info(&format!(
            "finalize live: stem=\"{}\" parts_casadas={} parts_no_dir=[{}]",
            stem,
            parts.len(),
            all_parts
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));

        // Ignora .part vazios (placeholders) e compara com o total dos fragmentos
        // ".part-FragN" do modo DVR — usa o caminho que realmente contém os dados
        // (um placeholder de 0 bytes não pode vencer horas de fragmentos).
        parts.retain(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false));
        let main_total: u64 = parts
            .iter()
            .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum();
        if frag_bytes(folder, stem) > main_total {
            let frag_parts = concat_frag_groups(folder, stem).await;
            if !frag_parts.is_empty() {
                parts = frag_parts;
            }
        }
        if parts.is_empty() {
            return None;
        }
        // Maior primeiro (o vídeo costuma ser maior que o áudio).
        parts.sort_by_key(|p| {
            std::cmp::Reverse(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        });

        let out = folder.join(format!("{}.{}", stem, ext));
        let mut cmd = tokio::process::Command::new(&self.ffmpeg_path);
        cmd.arg("-y");
        for p in &parts {
            cmd.arg("-i").arg(p);
        }
        cmd.arg("-c").arg("copy").arg(&out);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let muxed = cmd.output().await.map(|o| o.status.success()).unwrap_or(false)
            && std::fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false);

        let result = if muxed {
            Some(out.clone())
        } else {
            // Fallback: renomeia o maior .part para um arquivo utilizável.
            let _ = std::fs::remove_file(&out);
            let raw = folder.join(format!("{}.{}", stem, ext));
            if std::fs::rename(&parts[0], &raw).is_ok() {
                Some(raw)
            } else {
                None
            }
        };

        // Sucesso exige arquivo com conteúdo — nunca reportar um 0-byte como salvo.
        let result = result
            .filter(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false));

        // Só limpa os temporários após sucesso real; numa falha eles são a única
        // cópia dos dados e permitem recuperação manual.
        if result.is_some() {
            cleanup_partials(folder, stem);
        }
        result
    }

    pub async fn download_thumbnail_file(
        &self,
        url: &str,
        folder: &Path,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(folder).ok();
        let before: std::collections::HashSet<PathBuf> = std::fs::read_dir(folder)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();

        let template = folder.join("%(title)s.%(ext)s");
        let mut cmd = self.ytdlp_command();
        cmd.arg("--no-warnings")
            .arg("--no-playlist")
            .arg("--skip-download")
            .arg("--write-thumbnail")
            .arg("--convert-thumbnails")
            .arg("jpg")
            .arg("--ffmpeg-location")
            .arg(&self.ffmpeg_path)
            .arg("-o")
            .arg(&template)
            .arg(url);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let output = cmd.output().await?;
        if !output.status.success() {
            return Err(ytdlp_error(&output.stderr).into());
        }

        let is_img = |p: &Path| {
            matches!(
                p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(),
                Some("jpg") | Some("jpeg") | Some("png") | Some("webp")
            )
        };
        let new_file = std::fs::read_dir(folder)
            .ok()
            .and_then(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .find(|p| !before.contains(p) && is_img(p))
            });
        new_file.ok_or_else(|| "Miniatura não encontrada.".into())
    }

    pub async fn list_formats(
        &self,
        url: &str,
    ) -> Result<Vec<FormatRow>, Box<dyn std::error::Error>> {
        let mut cmd = self.ytdlp_command();
        cmd.arg("--no-warnings")
            .arg("--no-playlist")
            .arg("--skip-download")
            .arg("--dump-single-json")
            .arg(url);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let output = cmd.output().await?;
        if !output.status.success() {
            return Err(ytdlp_error(&output.stderr).into());
        }
        let json: YtJson = serde_json::from_slice(&output.stdout)?;

        let mut rows: Vec<FormatRow> = Vec::new();
        for f in json.formats {
            let has_v = f.vcodec.as_deref().map(|c| c != "none").unwrap_or(false);
            let has_a = f.acodec.as_deref().map(|c| c != "none").unwrap_or(false);
            if !has_v && !has_a {
                continue;
            }
            let kind = if has_v && has_a {
                "Vídeo+Áudio"
            } else if has_v {
                "Vídeo"
            } else {
                "Áudio"
            };
            let resolution = match f.height {
                Some(h) if h > 0 => format!("{}p", h),
                _ if has_a && !has_v => "—".to_string(),
                _ => f.format_note.clone().unwrap_or_else(|| "—".to_string()),
            };
            let codec = {
                let v = f.vcodec.as_deref().filter(|c| *c != "none").unwrap_or("");
                let a = f.acodec.as_deref().filter(|c| *c != "none").unwrap_or("");
                [v, a].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("/")
            };
            rows.push(FormatRow {
                id: f.format_id.unwrap_or_default(),
                ext: f.ext.unwrap_or_default(),
                resolution,
                fps: f.fps.map(|x| format!("{:.0}", x)).unwrap_or_default(),
                codec,
                kind: kind.to_string(),
                bitrate: f.tbr.map(|x| format!("{:.0}k", x)).unwrap_or_default(),
                size: f.filesize.or(f.filesize_approx),
            });
        }
        rows.sort_by(|a, b| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0)));
        Ok(rows)
    }
}

fn video_source_path(output: &Path) -> PathBuf {
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    let stem = output
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".to_string());
    parent.join(format!("{}.lumen-source.mkv", stem))
}

/// Extrai faixas do HTML do embed Spotify (`__NEXT_DATA__` ou JSON embutido).
/// Retorna pares `(ytsearch1:Artista - Faixa, "Artista - Faixa")`.
pub(super) fn parse_spotify_embed_tracks(html: &str) -> Vec<(String, String)> {
    // Preferência: script id="__NEXT_DATA__"; senão qualquer application/json.
    for json_str in extract_json_scripts(html) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json_str) {
            let items = collect_spotify_track_pairs(&v);
            if !items.is_empty() {
                return items;
            }
        }
    }
    Vec::new()
}

fn extract_json_scripts(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(idx) = rest.find("<script") {
        let after = &rest[idx..];
        let Some(gt) = after.find('>') else { break };
        let tag = &after[..gt + 1];
        let body_start = gt + 1;
        let Some(end) = after[body_start..].find("</script>") else { break };
        let body = after[body_start..body_start + end].trim();
        let prefer = tag.contains("__NEXT_DATA__") || tag.contains("application/json");
        if prefer && body.starts_with('{') {
            if tag.contains("__NEXT_DATA__") {
                out.insert(0, body.to_string());
            } else {
                out.push(body.to_string());
            }
        }
        rest = &after[body_start + end + 9..];
    }
    out
}

fn collect_spotify_track_pairs(v: &serde_json::Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk_json_for_tracks(v, &mut out);
    // Dedup preservando ordem.
    let mut seen = std::collections::HashSet::new();
    out.into_iter()
        .filter(|(_, title)| seen.insert(title.clone()))
        .collect()
}

fn walk_json_for_tracks(v: &serde_json::Value, out: &mut Vec<(String, String)>) {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(label) = spotify_track_label(map) {
                out.push((format!("ytsearch1:{}", label), label));
            }
            for val in map.values() {
                walk_json_for_tracks(val, out);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                walk_json_for_tracks(item, out);
            }
        }
        _ => {}
    }
}

/// Monta "Artista - Faixa" a partir de um objeto do embed.
///
/// Formato atual do embed (`__NEXT_DATA__`):
/// `{ "uri":"spotify:track:…", "title":"Song", "subtitle":"Artist", "entityType":"track" }`
///
/// Formato legado / oEmbed-like:
/// `{ "uri":"spotify:track:…", "name":"Song", "artists":[{"name":"Artist"}] }`
fn spotify_track_label(map: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let uri = map.get("uri").and_then(|u| u.as_str()).unwrap_or("");
    let entity = map
        .get("entityType")
        .and_then(|e| e.as_str())
        .unwrap_or("");
    let is_track = uri.contains(":track:") || entity.eq_ignore_ascii_case("track");
    if !is_track {
        return None;
    }

    // Embed atual: title + subtitle (artista).
    if let Some(title) = map.get("title").and_then(|t| t.as_str()) {
        let title = title.trim();
        if title.is_empty() {
            return None;
        }
        let artist = map
            .get("subtitle")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        return Some(if artist.is_empty() {
            title.to_string()
        } else {
            format!("{} - {}", artist, title)
        });
    }

    // Legado: name + artists[].name
    let name = map.get("name").and_then(|n| n.as_str())?.trim();
    if name.is_empty() {
        return None;
    }
    let artists = map
        .get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    Some(if artists.is_empty() {
        name.to_string()
    } else {
        format!("{} - {}", artists, name)
    })
}

fn move_subtitle_sidecars(source: &Path, output: &Path) {
    let Some(folder) = source.parent() else {
        return;
    };
    let source_stem = source
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    let output_stem = output
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    if source_stem.is_empty() || output_stem.is_empty() {
        return;
    }

    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_srt = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("srt"));
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_srt || !name.starts_with(&source_stem) {
            continue;
        }
        let destination = folder.join(format!("{}{}", output_stem, &name[source_stem.len()..]));
        let _ = std::fs::remove_file(&destination);
        let _ = std::fs::rename(path, destination);
    }
}

fn remove_subtitle_sidecars(source: &Path) {
    let Some(folder) = source.parent() else {
        return;
    };
    let source_stem = source
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    if source_stem.is_empty() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_srt = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("srt"));
        if is_srt
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with(&source_stem)
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[derive(serde::Deserialize)]
struct YtJson {
    title: Option<String>,
    duration: Option<f64>,
    uploader: Option<String>,
    channel: Option<String>,
    thumbnail: Option<String>,
    #[serde(default)]
    is_live: bool,
    #[serde(default)]
    live_status: Option<String>,
    #[serde(default)]
    formats: Vec<YtFormat>,
}

#[derive(serde::Deserialize)]
struct YtFormat {
    format_id: Option<String>,
    ext: Option<String>,
    height: Option<u32>,
    fps: Option<f64>,
    vcodec: Option<String>,
    acodec: Option<String>,
    tbr: Option<f64>,
    filesize: Option<i64>,
    filesize_approx: Option<i64>,
    format_note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_source_uses_a_temporary_mkv_next_to_final_output() {
        let source = video_source_path(Path::new("D:/downloads/clip.mp4"));
        assert_eq!(source, PathBuf::from("D:/downloads/clip.lumen-source.mkv"));
    }

    #[test]
    fn parse_spotify_embed_fixture_tracks_current_format() {
        // Formato real do embed em 2026: title/subtitle/entityType (não name/artists).
        let html = r#"
        <html><body>
        <script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"state":{"data":{"entity":{"trackList":[
          {"uri":"spotify:track:111","title":"Earrings","subtitle":"Malcolm Todd","entityType":"track"},
          {"uri":"spotify:track:222","title":"Song B","subtitle":"Artist Two","entityType":"track"}
        ]}}}}}}
        </script>
        </body></html>
        "#;
        let items = parse_spotify_embed_tracks(html);
        assert_eq!(items.len(), 2, "{:?}", items);
        assert_eq!(items[0].1, "Malcolm Todd - Earrings");
        assert_eq!(items[0].0, "ytsearch1:Malcolm Todd - Earrings");
        assert_eq!(items[1].1, "Artist Two - Song B");
    }

    #[test]
    fn parse_spotify_embed_fixture_tracks_legacy_name_artists() {
        let html = r#"
        <html><body>
        <script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"state":{"data":{"entity":{"trackList":[
          {"name":"Song A","uri":"spotify:track:111","artists":[{"name":"Artist One"}]},
          {"name":"Song B","uri":"spotify:track:222","artists":[{"name":"Artist Two"},{"name":"Feat"}]}
        ]}}}}}}
        </script>
        </body></html>
        "#;
        let items = parse_spotify_embed_tracks(html);
        assert_eq!(items.len(), 2, "{:?}", items);
        assert_eq!(items[0].1, "Artist One - Song A");
        assert_eq!(items[1].1, "Artist Two, Feat - Song B");
    }
}
