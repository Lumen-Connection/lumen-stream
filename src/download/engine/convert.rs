use std::path::PathBuf;

use crate::config::settings::ConvertEngine;

use super::models::{categorize, is_audio_format, AudioMeta, FileCategory, Progress};
use super::{images, DownloadEngine};

impl DownloadEngine {
    pub async fn convert_file<F>(
        &self,
        input: &str,
        output_path: &str,
        format: &str,
        preset: &str,
        engine: ConvertEngine,
        on_progress: F,
    ) -> Result<PathBuf, Box<dyn std::error::Error>>
    where
        F: Fn(Progress) + Send + Sync,
    {
        let input_path = PathBuf::from(input);
        let mut out = PathBuf::from(output_path);
        out.set_extension(format);

        if out == input_path {
            let stem = out
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "convertido".to_string());
            out.set_file_name(format!("{}_convertido.{}", stem, format));
        }

        // PDF / Office / Markdown / imagem→PDF não têm base temporal (out_time):
        // a UI mantém barra indeterminada. Só mídia A/V emite progresso real.
        match categorize(&input_path) {
            FileCategory::Document => {
                if format == "md" {
                    return self.convert_to_markdown(&input_path, &out).await;
                }
                if format == "txt" {
                    return self.pdf_to_text(&input_path, &out).await;
                }
                return self.pdf_to_images(&input_path, &out, format).await;
            }
            FileCategory::Office => {
                return self.office_convert(&input_path, &out, format, engine).await;
            }
            FileCategory::Markdown => {
                return self.convert_from_markdown(&input_path, &out, format).await;
            }
            _ => {}
        }

        if format == "pdf" {
            if !images::needs_ffmpeg_decode(&input_path) {
                return self.image_to_pdf(&input_path, &out).await;
            }
            let tmp = tempfile::Builder::new().suffix(".png").tempfile()?.into_temp_path();
            self.still_image(&input_path, &tmp, "png").await?;
            return self.image_to_pdf(&tmp, &out).await;
        }

        let done = if is_audio_format(format) {
            self.transcode_audio(
                &input_path,
                &out,
                format,
                &AudioMeta::default(),
                Some(&on_progress),
            )
            .await
        } else if categorize(&input_path) == FileCategory::Image && !matches!(format, "gif" | "mp4" | "webm") {
            self.still_image(&input_path, &out, format).await.map_err(Into::into)
        } else {
            self.transcode_media(&input_path, &out, preset, Some(&on_progress)).await
        };
        if done.is_err() && std::fs::metadata(&out).is_ok_and(|m| m.len() == 0) {
            let _ = std::fs::remove_file(&out); // não deixa um arquivo vazio para trás
        }
        done.map(|_| out)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::*;
    use crate::download::engine::formats_for;

    /// PSD mínimo: 8 x 6 px, RGB, sem compressão.
    fn psd() -> Vec<u8> {
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
        b.extend(6u32.to_be_bytes());
        b.extend(8u32.to_be_bytes());
        b.extend([0, 8, 0, 3]);
        b.extend([0; 12]);
        b.extend([0, 0]);
        b.extend((0..8 * 6 * 3).map(|i| i as u8));
        b
    }

    // Opt-in: precisa do ffmpeg do app. Converte uma amostra de cada tipo para
    // toda saída que a tela oferece e abre o resultado.
    // `cargo test every_offered_format -- --ignored --nocapture`
    #[ignore]
    #[tokio::test]
    async fn every_offered_format_really_converts() {
        let dir = tempfile::tempdir().unwrap();
        let eng = DownloadEngine::new(dir.path().join("out")).await.unwrap();
        let ff = |args: &[&str]| {
            let mut cmd = Command::new(eng.ffmpeg_path());
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(args);
            // Como no app: sem isso cada processo abre um console, e o ffmpeg às
            // vezes é interrompido quando ele fecha.
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
            let o = cmd.stdin(std::process::Stdio::null()).output().unwrap();
            let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
            (o.status.success(), if o.status.success() { e } else { format!("{} {e}", o.status) })
        };
        let video = ["-f", "lavfi", "-i", "testsrc=s=320x240:r=24:d=1"];
        let audio = ["-f", "lavfi", "-i", "sine=d=1"];
        let alpha = ["-f", "lavfi", "-i", "color=c=red@0.0:s=161x121:r=10:d=1,format=rgba,drawbox=20:20:60:60:lime@1:fill:replace=1"];
        let photo = ["-f", "lavfi", "-i", "testsrc=s=641x361:d=1"];
        let mut samples: Vec<(&str, Vec<&str>)> = vec![
            ("anim.gif", alpha.to_vec()),
            ("t.png", [&alpha[..], &["-frames:v", "1"]].concat()),
            ("foto.jpg", [&photo[..], &["-frames:v", "1"]].concat()),
            ("a.avif", [&photo[..], &["-frames:v", "1", "-c:v", "libaom-av1", "-cpu-used", "8", "-pix_fmt", "yuv420p"]].concat()),
            ("a.tga", [&photo[..], &["-frames:v", "1"]].concat()),
            ("a.jp2", [&photo[..], &["-frames:v", "1"]].concat()),
            ("a.ico", [&photo[..], &["-frames:v", "1", "-s", "64x64"]].concat()),
        ];
        for a in ["a.mp3", "a.ac3", "a.eac3", "a.wv", "a.tta", "a.mka", "a.caf", "a.aiff", "a.wma"] {
            samples.push((a, audio.to_vec()));
        }
        samples.push(("cinema.ac3", [&audio[..], &["-ac", "6"]].concat()));
        for v in ["v.mp4", "v.webm", "v.mpg", "v.vob", "v.ogv", "v.mts", "v.asf", "v.flv"] {
            let mut s = [&video[..], &audio[..]].concat();
            if v == "v.flv" {
                s.extend(["-ar", "44100"]);
            }
            samples.push((v, s));
        }
        let outs = |p: &Path| p.to_string_lossy().to_string();
        let mut bad = Vec::new();
        let mut done = 0;
        std::fs::write(dir.path().join("a.psd"), psd()).unwrap();
        samples.push(("a.psd", vec![]));
        for (name, args) in &samples {
            let src = dir.path().join(name);
            let srcs = src.to_string_lossy().to_string();
            if !args.is_empty() {
                let (ok, e) = ff(&[&args[..], &[srcs.as_str()]].concat());
                assert!(ok, "amostra {name}: {e}");
            }
            for f in formats_for(&[&src]) {
                let mut presets = vec![""];
                if categorize(&src) == FileCategory::Video && *name == "v.mp4" {
                    match f {
                        "mp4" | "mkv" | "webm" | "avi" | "mov" => presets.extend(["compress", "480", "manual:120:10:300k:96k"]),
                        "gif" => presets.extend(["gif:160:8", "gif:0:0"]),
                        _ => {}
                    }
                }
                for p in presets {
                    let out = dir.path().join(format!("out/{}-{}.{f}", name.replace('.', "_"), p.replace(':', "_")));
                    let r = eng.convert_file(&srcs, &out.to_string_lossy(), f, p, ConvertEngine::Auto, |_| {}).await;
                    done += 1;
                    let problem = match r {
                        Err(e) => Some(e.to_string()),
                        Ok(o) if f == "pdf" => (std::fs::read(&o).unwrap().get(..5) != Some(b"%PDF-")).then(|| "não é PDF".into()),
                        Ok(o) => {
                            let (ok, e) = ff(&["-i", &o.to_string_lossy(), "-f", "null", "-"]);
                            (!ok || !e.is_empty()).then_some(e)
                        }
                    };
                    // O canto da amostra é vazado, e onde cabe tem de continuar assim.
                    let problem = problem.or_else(|| {
                        let clear = matches!(f, "png" | "webp" | "avif" | "gif" | "tiff" | "ico");
                        if *name != "t.png" || !clear {
                            return None;
                        }
                        let png = dir.path().join("canto.png");
                        // O ffmpeg lê a transparência do AVIF num fluxo separado.
                        let mut a = vec!["-i", &outs(&out), "-frames:v", "1", "-update", "1"].into_iter().map(String::from).collect::<Vec<_>>();
                        if f == "avif" {
                            a.splice(2..2, ["-filter_complex", "[0:v:0][0:v:1]alphamerge"].map(String::from));
                        }
                        a.push(outs(&png));
                        let (ok, e) = ff(&a.iter().map(String::as_str).collect::<Vec<_>>());
                        if !ok {
                            return Some(format!("transparência: {e}"));
                        }
                        let px = image::open(&png).unwrap().to_rgba8();
                        (px.get_pixel(2, 2).0[3] != 0).then(|| "perdeu a transparência".into())
                    });
                    if let Some(e) = problem {
                        bad.push(format!("{name} -> {f} [{p}]: {}", e.escape_debug()));
                    }
                }
            }
        }
        if let Ok(keep) = std::env::var("LUMEN_KEEP") {
            for e in std::fs::read_dir(dir.path().join("out")).unwrap().flatten() {
                std::fs::copy(e.path(), Path::new(&keep).join(e.file_name())).unwrap();
            }
        }
        println!("{done} conversões, {} com problema", bad.len());
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }
}
