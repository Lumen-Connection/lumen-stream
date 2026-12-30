use crate::app::{App, DownloadPhase, MediaType};
use crate::config::settings::ConvertEngine;
use crate::ui::theme;

const IMAGES: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tif", "tiff", "ico", "heic", "heif", "psd", "tga", "jp2",
];

pub fn render(app: &mut App, _ctx: &egui::Context, ui: &mut egui::Ui) {
    let s = crate::ui::i18n::s(app.config.lang);

    theme::page_header(ui, s.conv_title, s.conv_subtitle);
    ui.add_space(20.0);

    let mut pick = false;
    let mut multi_pdf = false;
    let mut batch_pick = false;
    let mut frames = false;
    let mut transcribe = false;
    theme::card_frame().show(ui, |ui| {
        // A linha já nasce com a altura do botão, para o texto ficar no meio dele.
        let row = egui::vec2(ui.available_width(), 40.0);
        // O botão vem primeiro: o texto fica com o que sobra e quebra a linha se precisar.
        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let btn = theme::accent_button(s.conv_pick).min_size(egui::vec2(180.0, 40.0));
            if ui.add(btn).clicked() {
                pick = true;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let hint = egui::RichText::new(s.conv_pick_hint).color(theme::text_faint()).size(13.0);
                ui.add(egui::Label::new(hint).wrap());
            });
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::ghost_button(if app.config.lang == crate::ui::i18n::Lang::Pt { "\u{e758}  Juntar imagens em PDF" } else { "\u{e758}  Combine images into a PDF" })).clicked() {
                multi_pdf = true;
            }
            if ui.add(theme::ghost_button(s.batch_convert)).clicked() {
                batch_pick = true;
            }
            if ui.add(theme::ghost_button(s.extract_frames)).clicked() {
                frames = true;
            }
            if ui.add(theme::ghost_button(s.transcribe)).clicked() {
                transcribe = true;
            }
        });
    });
    if pick {
        pick_and_configure(app);
    }
    if multi_pdf {
        images_to_pdf_flow(app);
    }
    if batch_pick {
        pick_batch(app);
    }
    if frames {
        extract_frames_flow(app);
    }
    if transcribe {
        transcribe_flow(app);
    }

    ui.add_space(16.0);
    song_transcript_card(app, ui);

    ui.add_space(16.0);
    watermark_card(app, ui);

    ui.add_space(16.0);
    pdf_card(app, ui);

    ui.add_space(16.0);
    image_batch_card(app, ui);

    if !app.batch_convert.is_empty() {
        ui.add_space(12.0);
        batch_panel(app, ui, s);
    }

    ui.add_space(20.0);

    let history = app.history_for("convert", app.config.max_history);
    crate::ui::history::render(
        app,
        ui,
        "convert",
        s.col_file,
        s.hist_conversions,
        &history,
        None,
    );
}

fn pick_and_configure(app: &mut App) {
    if let Some(picked) = rfd::FileDialog::new().pick_file() {
        configure_for_file(app, picked);
    }
}

fn pick_batch(app: &mut App) {
    let Some(files) = rfd::FileDialog::new().pick_files() else {
        return;
    };
    if files.is_empty() {
        return;
    }
    let formats = crate::download::engine::formats_for(&files);
    if formats.is_empty() {
        let mut op = app.operation.lock().unwrap();
        op.phase = DownloadPhase::Failed(
            crate::download::engine::MIXED.to_string(),
        );
        return;
    }
    let src_ext = files[0]
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    app.batch_convert_format = formats
        .iter()
        .find(|f| **f != src_ext)
        .copied()
        .unwrap_or(formats[0])
        .to_string();
    app.batch_convert = files;
}

fn batch_panel(app: &mut App, ui: &mut egui::Ui, s: &crate::ui::i18n::Strings) {
    use crate::download::engine::{categorize, formats_for, FileCategory};
    let category = categorize(&app.batch_convert[0]);
    let formats = formats_for(&app.batch_convert);
    let mut start = false;
    let mut cancel = false;

    theme::card_frame().show(ui, |ui| {
        ui.label(
            egui::RichText::new(format!("{} ({})", s.batch_convert, app.batch_convert.len()))
                .color(theme::text())
                .family(theme::bold()),
        );
        ui.add_space(6.0);
        ui.label(s.f_format);
        ui.horizontal_wrapped(|ui| {
            for f in &formats {
                let sel = app.batch_convert_format == *f;
                if ui
                    .add(theme::choice(*f, sel))
                    .clicked()
                {
                    app.batch_convert_format = f.to_string();
                }
            }
        });
        if category == FileCategory::Office {
            ui.add_space(6.0);
            let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
            let eng = match app.config.convert_engine {
                ConvertEngine::Auto => if pt { "Automático" } else { "Automatic" },
                ConvertEngine::Rust => if pt { "Rust puro" } else { "Pure Rust" },
                ConvertEngine::LibreOffice => "LibreOffice",
                ConvertEngine::MsOffice => "MS Office",
            };
            ui.label(
                egui::RichText::new(if pt {
                    format!("\u{e272}  Motor: {}. Troque em Configurações para mais fidelidade", eng)
                } else {
                    format!("\u{e272}  Engine: {}. Change it in Settings for higher fidelity", eng)
                })
                .color(theme::text_faint())
                .size(12.0),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(theme::accent_button(s.batch_start)).clicked() {
                start = true;
            }
            if ui.add(theme::ghost_button(s.btn_cancel)).clicked() {
                cancel = true;
            }
        });
    });

    if cancel {
        app.batch_convert.clear();
    }
    if start {
        start_batch_convert(app);
    }
}

fn start_batch_convert(app: &mut App) {
    let files = std::mem::take(&mut app.batch_convert);
    let format = app.batch_convert_format.clone();
    let engine = app.engine.clone();
    let convert_engine = app.config.convert_engine;
    let op_state = app.operation.clone();
    let db = crate::db::database::Database::open(&app.config.db_path());

    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Convertendo em lote...".to_string());
        op.progress = None;
    }

    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        let total = files.len();
        let mut last_path = String::new();
        let mut errors = 0;
        for (i, file) in files.iter().enumerate() {
            {
                let mut op = op_state.lock().unwrap();
                op.phase =
                    DownloadPhase::Downloading(format!("Convertendo {}/{}...", i + 1, total));
                // Fração global = (itens prontos + progresso do item atual) / total.
                op.progress = Some(i as f32 / total as f32);
            }
            let folder = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "saida".to_string());
            let out = folder.join(format!("{}.{}", stem, format));
            let op_cb = op_state.clone();
            let on_progress = move |pr: crate::download::engine::Progress| {
                if let Ok(mut s) = op_cb.lock() {
                    let base = i as f32 / total as f32;
                    let step = (pr.fraction.clamp(0.0, 1.0) as f32) / total as f32;
                    s.progress = Some((base + step).clamp(0.0, 1.0));
                }
            };
            match eng
                .convert_file(
                    &file.to_string_lossy(),
                    &out.to_string_lossy(),
                    &format,
                    "",
                    convert_engine,
                    on_progress,
                )
                .await
            {
                Ok(p) => {
                    let size = std::fs::metadata(&p).ok().map(|m| m.len() as i64);
                    db.add_history(
                        "",
                        &stem,
                        "convert",
                        &format,
                        "",
                        &folder.to_string_lossy(),
                        &p.to_string_lossy(),
                        size,
                    );
                    last_path = p.to_string_lossy().to_string();
                }
                Err(_) => errors += 1,
            }
        }
        let mut op = op_state.lock().unwrap();
        if errors == total {
            op.phase = DownloadPhase::Failed(crate::download::engine::NOT_CONVERTED.to_string());
        } else {
            op.phase = DownloadPhase::Completed(last_path);
        }
    }));
}

fn images_to_pdf_flow(app: &mut App) {
    let Some(files) = rfd::FileDialog::new()
        .add_filter("Imagens", IMAGES)
        .pick_files()
    else {
        return;
    };
    if files.is_empty() {
        return;
    }
    let Some(mut out) = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .set_file_name("imagens.pdf")
        .save_file()
    else {
        return;
    };
    out.set_extension("pdf");

    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let db = crate::db::database::Database::open(&app.config.db_path());
    let folder = out
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let title = out
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "imagens.pdf".to_string());

    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Gerando PDF...".to_string());
        op.progress = None;
    }

    app.download_task = Some(tokio::spawn(async move {
        match engine {
            Some(eng) => match eng.images_to_pdf_multi(files, &out).await {
                Ok(p) => {
                    let size = std::fs::metadata(&p).ok().map(|m| m.len() as i64);
                    db.add_history(
                        "",
                        &title,
                        "convert",
                        "pdf",
                        "",
                        &folder.to_string_lossy(),
                        &p.to_string_lossy(),
                        size,
                    );
                    op_state.lock().unwrap().phase =
                        DownloadPhase::Completed(p.to_string_lossy().to_string());
                }
                Err(e) => {
                    op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string());
                }
            },
            None => {
                op_state.lock().unwrap().phase =
                    DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            }
        }
    }));
}

fn extract_frames_flow(app: &mut App) {
    let Some(file) = rfd::FileDialog::new()
        .add_filter("Vídeo", &["mp4", "mkv", "webm", "avi", "mov", "flv", "m4v"])
        .pick_file()
    else {
        return;
    };
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let db = crate::db::database::Database::open(&app.config.db_path());
    let folder = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "frames".to_string());
    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Extraindo frames...".to_string());
        op.progress = None;
    }
    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        match eng.extract_frames(&file.to_string_lossy(), 1).await {
            Ok(dir) => {
                db.add_history(
                    "",
                    &stem,
                    "convert",
                    "png",
                    "",
                    &folder.to_string_lossy(),
                    &dir.to_string_lossy(),
                    None,
                );
                op_state.lock().unwrap().phase =
                    DownloadPhase::Completed(dir.to_string_lossy().to_string());
            }
            Err(e) => op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string()),
        }
    }));
}

/// Transcrever uma música da biblioteca: a que está tocando ou uma procurada.
fn song_transcript_card(app: &mut App, ui: &mut egui::Ui) {
    if app.music.tracks.is_empty() {
        return;
    }
    let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
    let say = |a: &'static str, b: &'static str| if pt { a } else { b };
    let mut chosen = None;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, say("Transcrever uma música", "Transcribe a song"));
        let current = app.music.current().filter(|t| !t.missing).map(|t| (t.title.clone(), t.path.clone()));
        if let Some((title, path)) = current {
            let label = format!("{}  {}", egui_phosphor::regular::ARTICLE, say("Transcrever a que está tocando", "Transcribe what's playing"));
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::ghost_button(&label)).clicked() {
                    chosen = Some(path);
                }
                ui.add(egui::Label::new(egui::RichText::new(title).color(theme::text_muted())).truncate());
            });
        }
        let id = egui::Id::unique("transcrever-busca");
        let mut query = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut query)
                .hint_text(say("Procurar na biblioteca", "Search the library"))
                .desired_width(f32::INFINITY),
        );
        let needle = query.trim().to_lowercase();
        ui.data_mut(|d| d.insert_temp(id, query));
        let found: Vec<_> = app
            .music
            .tracks
            .iter()
            .filter(|t| !t.missing)
            .filter(|t| t.title.to_lowercase().contains(&needle) || t.artist.to_lowercase().contains(&needle))
            .take(5)
            .map(|t| (t.title.clone(), t.artist.clone(), t.path.clone()))
            .collect();
        for (title, artist, path) in found {
            if theme::list_row(ui, egui_phosphor::regular::TEXT_ALIGN_LEFT, &title, &artist).clicked() {
                chosen = Some(path);
            }
        }
        let st = crate::ui::i18n::s(app.config.lang);
        egui::CollapsingHeader::new(st.lrc_paste_toggle)
            .id_salt("letra-colada")
            .default_open(!app.pasted_lyrics.trim().is_empty())
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut app.pasted_lyrics)
                        .hint_text(st.lrc_paste_hint)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
                ui.label(egui::RichText::new(st.lrc_paste_note).color(theme::text_faint()).size(12.0));
            });
        let note = say("A letra sincronizada (.lrc) aparece para você revisar; só ao salvar ela vai para a música e para a aba Letra.", "The synced lyrics (.lrc) open for you to review; only when you save do they go to the song and the Lyrics tab.");
        ui.label(egui::RichText::new(note).color(theme::text_faint()).size(12.0));
    });
    if let Some(path) = chosen {
        transcribe_song(app, path.into());
    }
}

fn transcribe_flow(app: &mut App) {
    let Some(file) = rfd::FileDialog::new()
        .add_filter(
            "Áudio/Vídeo",
            &["mp3", "m4a", "wav", "flac", "ogg", "opus", "mp4", "mkv", "webm", "mov", "avi"],
        )
        .pick_file()
    else {
        return;
    };
    transcribe_file(app, file);
}

/// Transcreve uma música e abre o LRC para revisão (com a letra colada, se houver).
/// Nada é gravado ao lado da música até o usuário salvar.
pub fn transcribe_song(app: &mut App, file: std::path::PathBuf) {
    let busy = matches!(
        app.operation.lock().unwrap().phase,
        DownloadPhase::Fetching | DownloadPhase::Configuring | DownloadPhase::Downloading(_)
    );
    if busy {
        let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
        let msg = if pt { "Espere a tarefa em andamento terminar." } else { "Wait for the current task to finish." };
        app.toast(msg, true);
        return;
    }
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let incoming = app.lrc_incoming.clone();
    let translate = app.config.transcribe_translate;
    let pasted = app.pasted_lyrics.clone();
    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Transcrevendo (Whisper)...".to_string());
        op.progress = None;
    }
    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase = DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        match eng.transcribe_lrc(&file.to_string_lossy(), "", translate).await {
            Ok(heard) => {
                let text = if pasted.trim().is_empty() {
                    heard.trim().to_string()
                } else {
                    crate::music::lrc::lrc_from_lyrics(&pasted, &heard)
                };
                *incoming.lock().unwrap() = Some(Ok(crate::ui::lrc_editor::LrcDraft { song: file, text }));
                op_state.lock().unwrap().phase = DownloadPhase::Idle;
            }
            Err(e) => op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string()),
        }
    }));
}

/// Gera o `.txt` ao lado do arquivo. O andamento aparece em qualquer aba.
pub fn transcribe_file(app: &mut App, file: std::path::PathBuf) {
    let busy = matches!(
        app.operation.lock().unwrap().phase,
        DownloadPhase::Fetching | DownloadPhase::Configuring | DownloadPhase::Downloading(_)
    );
    if busy {
        let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
        let msg = if pt { "Espere a tarefa em andamento terminar." } else { "Wait for the current task to finish." };
        app.toast(msg, true);
        return;
    }
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let db = crate::db::database::Database::open(&app.config.db_path());
    let translate = app.config.transcribe_translate;
    let folder = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "transcricao".to_string());
    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Transcrevendo (Whisper)...".to_string());
        op.progress = None;
    }
    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        match eng.transcribe(&file.to_string_lossy(), "", translate).await {
            Ok(p) => {
                db.add_history(
                    "",
                    &stem,
                    "convert",
                    "txt",
                    "",
                    &folder.to_string_lossy(),
                    &p.to_string_lossy(),
                    None,
                );
                op_state.lock().unwrap().phase =
                    DownloadPhase::Completed(p.to_string_lossy().to_string());
            }
            Err(e) => op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string()),
        }
    }));
}

pub fn configure_for_file(app: &mut App, picked: std::path::PathBuf) {
    use crate::download::engine::formats_for;

    let stem = picked
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "arquivo".to_string());
    let folder = picked
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| app.config.default_download_dir.clone());
    let src_ext = picked
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let formats = formats_for(&[&picked]);

    if formats.is_empty() {
        let mut op = app.operation.lock().unwrap();
        op.phase = DownloadPhase::Failed(if app.config.lang == crate::ui::i18n::Lang::Pt {
            format!("O Volumen não converte arquivos .{src_ext}. Escolha um vídeo, áudio, imagem ou documento.")
        } else {
            format!("Volumen can't convert .{src_ext} files. Pick a video, audio, image or document.")
        });
        return;
    }

    let default_format = formats
        .iter()
        .find(|f| **f != src_ext)
        .copied()
        .unwrap_or(formats[0]);

    let mut op = app.operation.lock().unwrap();
    op.media_type = MediaType::Convert;
    op.source_file = picked.clone();
    op.title = picked
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(stem.clone());
    op.file_name = format!("{}.{}", stem, default_format);
    op.folder_path = folder;
    op.create_subfolder = false;
    op.subfolder_name = String::new();
    op.output_format = default_format.to_string();
    op.quality = String::from("best");
    op.convert_preset = String::new();
    op.url = String::new();
    op.phase = DownloadPhase::Configuring;
}

fn watermark_card(app: &mut App, ui: &mut egui::Ui) {
    let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
    let mut pick_img = false;
    let mut apply = false;
    let mut apply_batch = false;
    let mut changed = false;

    theme::card_frame().show(ui, |ui| {
        ui.label(
            egui::RichText::new(if pt { "\u{e210} Marca d'água" } else { "\u{e210} Watermark" })
                .color(theme::text())
                .size(16.0)
                .family(theme::bold()),
        );
        ui.label(
            egui::RichText::new(if pt {
                "Insira sua marca (imagem PNG/JPG) sobre um vídeo baixado."
            } else {
                "Overlay your mark (PNG/JPG image) onto a downloaded video."
            })
            .color(theme::text_muted())
            .size(12.0),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            if ui.add(theme::ghost_button(if pt { "\u{e2ca} Escolher imagem" } else { "\u{e2ca} Choose image" })).clicked() {
                pick_img = true;
            }
            let name = std::path::Path::new(&app.config.watermark_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| if pt { "(nenhuma)".into() } else { "(none)".into() });
            ui.label(egui::RichText::new(name).color(theme::text_faint()).size(12.0));
        });

        if !app.config.watermark_path.trim().is_empty() {
            let key = std::path::PathBuf::from(&app.config.watermark_path);
            if !app.gallery_textures.contains_key(&key) {
                if let Some(tex) = crate::app::load_texture_from_file(ui.ctx(), &key) {
                    app.gallery_textures.insert(key.clone(), tex);
                }
            }
            if let Some(tex) = app.gallery_textures.get(&key) {
                let [w, h] = tex.resolution();
                let tw = 90.0;
                let th = (tw * h as f32 / w.max(1) as f32).min(90.0);
                ui.add_space(4.0);
                ui.add(egui::Image::from_texture((tex.id(), egui::vec2(tw, th))));
            }
        }
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(if pt { "Posição" } else { "Position" });
            let opts = [
                ("tl", "\u{e090}"), ("tr", "\u{e092}"), ("center", egui_phosphor::regular::DOT_OUTLINE), ("bl", "\u{e040}"), ("br", "\u{e042}"),
            ];
            for (val, label) in opts {
                let sel = app.config.watermark_pos == val;
                if ui.add(theme::choice(label, sel)).clicked() && !sel {
                    app.config.watermark_pos = val.to_string();
                    changed = true;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(if pt { "Tamanho %" } else { "Size %" });
            let mut sc = app.config.watermark_scale;
            if ui.add(egui::Slider::new(&mut sc, 5..=200)).changed() {
                app.config.watermark_scale = sc;
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label(if pt { "Opacidade" } else { "Opacity" });
            let mut op = app.config.watermark_opacity;
            if ui.add(egui::Slider::new(&mut op, 0.1..=1.0)).changed() {
                app.config.watermark_opacity = op;
                changed = true;
            }
        });
        ui.add_space(8.0);

        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add(theme::ghost_button(if pt { "\u{e8c2} Selecionar vídeo..." } else { "\u{e8c2} Select video..." }))
                .clicked()
            {
                if let Some(v) = rfd::FileDialog::new()
                    .add_filter("Vídeo", &["mp4", "mkv", "webm", "avi", "mov"])
                    .pick_file()
                {
                    app.wm_preview_video = Some(v);
                    app.wm_preview_sig.clear();
                    app.wm_preview_tex = None;
                }
            }
            if let Some(v) = &app.wm_preview_video {
                let name = v
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                ui.label(egui::RichText::new(name).color(theme::text_faint()).size(12.0));
            }
        });

        if app.wm_preview_video.is_some() && !app.config.watermark_path.trim().is_empty() {
            let sig = format!(
                "{}|{}|{}|{}|{}",
                app.wm_preview_video.as_ref().unwrap().to_string_lossy(),
                app.config.watermark_path,
                app.config.watermark_pos,
                app.config.watermark_scale,
                app.config.watermark_opacity,
            );
            if !ui.input(|i| i.pointer.any_down()) {
                app.request_wm_preview(sig);
            }
            ui.add_space(6.0);
            if let Some(tex) = &app.wm_preview_tex {
                let [w, h] = tex.resolution();
                let tw = (ui.available_width() - 2.0).min(w as f32);
                let th = tw * h as f32 / w.max(1) as f32;
                ui.add(egui::Image::from_texture((tex.id(), egui::vec2(tw, th))));
            }
            if app.wm_preview_busy {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(
                        egui::RichText::new(if pt { "Atualizando prévia..." } else { "Updating preview..." })
                            .color(theme::text_muted())
                            .size(12.0),
                    );
                });
            }
        } else {
            ui.label(
                egui::RichText::new(if pt {
                    "Selecione um vídeo para ver a marca aplicada e confirmar."
                } else {
                    "Select a video to preview the mark applied and confirm."
                })
                .color(theme::text_faint())
                .size(12.0),
            );
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        let has_wm = !app.config.watermark_path.trim().is_empty();
        let has_video = app.wm_preview_video.is_some();
        ui.horizontal(|ui| {
            let btn = theme::accent_button(if pt {
                "\u{e184} Aplicar e salvar"
            } else {
                "\u{e184} Apply & save"
            })
            .min_size(egui::vec2(160.0, 36.0));
            if ui.add_enabled(has_wm && has_video, btn).clicked() {
                apply = true;
            }
            let bbtn = theme::ghost_button(if pt {
                "Aplicar em vários..."
            } else {
                "Apply to several..."
            });
            if ui.add_enabled(has_wm, bbtn).clicked() {
                apply_batch = true;
            }
        });
        if has_wm && !has_video {
            ui.label(
                egui::RichText::new(if pt {
                    "Selecione um vídeo acima para habilitar."
                } else {
                    "Select a video above to enable."
                })
                .color(theme::text_faint())
                .size(12.0),
            );
        }
        if !has_wm {
            ui.label(
                egui::RichText::new(if pt {
                    "Escolha a imagem da marca primeiro."
                } else {
                    "Choose the mark image first."
                })
                .color(theme::text_faint())
                .size(12.0),
            );
        }
    });

    if pick_img {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Imagem", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        {
            app.config.watermark_path = p.to_string_lossy().to_string();
            changed = true;
        }
    }
    if changed {
        app.config.save();
    }
    if apply {
        watermark_flow(app);
    }
    if apply_batch {
        watermark_batch_flow(app);
    }
}

fn watermark_batch_flow(app: &mut App) {
    let Some(videos) = rfd::FileDialog::new()
        .add_filter("Vídeo", &["mp4", "mkv", "webm", "avi", "mov"])
        .pick_files()
    else {
        return;
    };
    if videos.is_empty() {
        return;
    }
    let total = videos.len();
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let db_path = app.config.db_path();
    let wm = app.config.watermark_path.clone();
    let pos = app.config.watermark_pos.clone();
    let scale = app.config.watermark_scale;
    let opacity = app.config.watermark_opacity;

    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading(format!("Marca d'água (0/{})...", total));
        op.progress = None;
    }

    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        let db = crate::db::database::Database::open(&db_path);
        let mut done = 0usize;
        let mut last_ok: Option<String> = None;
        let mut last_err: Option<String> = None;
        for (i, video) in videos.iter().enumerate() {
            op_state.lock().unwrap().phase =
                DownloadPhase::Downloading(format!("Marca d'água ({}/{})...", i + 1, total));
            let stem = video
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "video".to_string());
            let ext = video
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_else(|| "mp4".to_string());
            let folder = video.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let out = folder.join(format!("{}_marca.{}", stem, ext));
            match eng
                .watermark_video(
                    &video.to_string_lossy(),
                    &wm,
                    &out.to_string_lossy(),
                    &pos,
                    scale,
                    opacity,
                )
                .await
            {
                Ok(p) => {
                    let size = std::fs::metadata(&p).ok().map(|m| m.len() as i64);
                    let title = out
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    db.add_history(
                        "",
                        &title,
                        "convert",
                        &ext,
                        "",
                        &folder.to_string_lossy(),
                        &p.to_string_lossy(),
                        size,
                    );
                    done += 1;
                    last_ok = Some(p.to_string_lossy().to_string());
                }
                Err(e) => last_err = Some(e.to_string()),
            }
        }
        let mut op = op_state.lock().unwrap();
        if done > 0 {
            op.phase = DownloadPhase::Completed(last_ok.unwrap_or_else(|| format!("{} vídeos", done)));
        } else {
            op.phase = DownloadPhase::Failed(
                last_err.unwrap_or_else(|| crate::download::engine::NO_VIDEO_DONE.to_string()),
            );
        }
    }));
}

fn watermark_flow(app: &mut App) {
    let Some(video) = app.wm_preview_video.clone() else {
        return;
    };
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".to_string());
    let ext = video
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "mp4".to_string());
    let folder = video.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let out = folder.join(format!("{}_marca.{}", stem, ext));

    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let db = crate::db::database::Database::open(&app.config.db_path());
    let wm = app.config.watermark_path.clone();
    let pos = app.config.watermark_pos.clone();
    let scale = app.config.watermark_scale;
    let opacity = app.config.watermark_opacity;
    let title = out
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let folder_s = folder.to_string_lossy().to_string();

    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading("Aplicando marca d'água...".to_string());
        op.progress = None;
    }

    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        match eng
            .watermark_video(
                &video.to_string_lossy(),
                &wm,
                &out.to_string_lossy(),
                &pos,
                scale,
                opacity,
            )
            .await
        {
            Ok(p) => {
                let size = std::fs::metadata(&p).ok().map(|m| m.len() as i64);
                db.add_history("", &title, "convert", &ext, "", &folder_s, &p.to_string_lossy(), size);
                op_state.lock().unwrap().phase =
                    DownloadPhase::Completed(p.to_string_lossy().to_string());
            }
            Err(e) => {
                op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string());
            }
        }
    }));
}

/// Centraliza uma linha horizontal no card.
/// `ui.horizontal` sozinho ocupa a largura toda e alinha à esquerda mesmo
/// dentro de `vertical_centered` — medimos a largura do conteúdo no frame
/// anterior e aplicamos padding simétrico.
fn centered_h_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.scope_id().with(id_salt);
    let content_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(id))
        .unwrap_or(120.0);
    ui.horizontal(|ui| {
        let pad = ((ui.available_width() - content_w) * 0.5).max(0.0);
        ui.add_space(pad);
        let start_x = ui.cursor().left();
        add_contents(ui);
        let used = (ui.cursor().left() - start_x).max(1.0);
        ui.ctx().data_mut(|d| d.insert_temp(id, used));
    });
}

fn image_batch_card(app: &mut App, ui: &mut egui::Ui) {
    let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
    let mut pick = false;
    let mut convert = false;
    let mut clear = false;
    let mut pick_dir = false;
    let mut remove_at: Option<usize> = None;
    let mut cfg_dirty = false;

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(if pt {
                    "\u{e2ca} Imagens em lote"
                } else {
                    "\u{e2ca} Batch images"
                })
                .color(theme::text())
                .size(16.0)
                .family(theme::bold()),
            );
            ui.label(
                egui::RichText::new(if pt {
                    "Converte/redimensiona/comprime várias imagens de uma vez (inclui HEIC)."
                } else {
                    "Convert/resize/compress many images at once (HEIC included)."
                })
                .color(theme::text_muted())
                .size(12.0),
            );
            ui.add_space(8.0);

            centered_h_row(ui, "img_batch_fmt", |ui| {
                ui.label(if pt { "Formato" } else { "Format" });
                for f in ["jpg", "png", "webp", "avif"] {
                    let sel = app.config.image_format == f;
                    if ui.add(theme::choice(f, sel)).clicked() {
                        app.config.image_format = f.to_string();
                        cfg_dirty = true;
                    }
                }
            });
            ui.add_space(6.0);

            // Presets de largura no lugar do slider 0..=3840.
            centered_h_row(ui, "img_batch_w", |ui| {
                ui.label(if pt { "Largura" } else { "Width" });
                for (label, w) in [
                    (if pt { "Original" } else { "Original" }, 0u32),
                    ("720", 720),
                    ("1080", 1080),
                    ("1920", 1920),
                    ("3840", 3840),
                ] {
                    let sel = app.config.image_max_width == w;
                    if ui.add(theme::choice(label, sel)).clicked() {
                        app.config.image_max_width = w;
                        cfg_dirty = true;
                    }
                }
            });

            // PNG é sem perdas: o slider de qualidade não tem efeito.
            if app.config.image_format != "png" {
                centered_h_row(ui, "img_batch_q", |ui| {
                    ui.label(if pt { "Qualidade" } else { "Quality" });
                    if ui
                        .add_sized(
                            egui::vec2(160.0, 18.0),
                            egui::Slider::new(&mut app.config.image_quality, 10..=100),
                        )
                        .changed()
                    {
                        cfg_dirty = true;
                    }
                });
            } else {
                ui.label(
                    egui::RichText::new(if pt {
                        "PNG não perde qualidade."
                    } else {
                        "PNG keeps full quality."
                    })
                    .color(theme::text_faint())
                    .size(12.0),
                );
            }

            ui.add_space(8.0);
            if ui
                .add(theme::ghost_button(if pt {
                    "Selecionar imagens…"
                } else {
                    "Select images…"
                }))
                .clicked()
            {
                pick = true;
            }

            if !app.image_batch_files.is_empty() {
                ui.add_space(8.0);
                let n = app.image_batch_files.len();
                ui.label(
                    egui::RichText::new(if pt {
                        format!("Imagens selecionadas: {}", n)
                    } else {
                        format!("Images selected: {}", n)
                    })
                    .color(theme::text())
                    .family(theme::bold()),
                );

                // Pasta de destino visível e alterável.
                let default_dir = app
                    .image_batch_files
                    .first()
                    .and_then(|f| f.parent())
                    .map(|p| p.join("imagens_convertidas"))
                    .unwrap_or_else(|| std::path::PathBuf::from("imagens_convertidas"));
                if app.image_batch_out_dir.is_none() {
                    app.image_batch_out_dir = Some(default_dir.clone());
                }
                let dir_txt = app
                    .image_batch_out_dir
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                centered_h_row(ui, "img_batch_dir", |ui| {
                    ui.label(
                        egui::RichText::new(if pt { "Destino:" } else { "Output:" })
                            .color(theme::text_muted())
                            .size(12.0),
                    );
                    ui.label(
                        egui::RichText::new(truncate_path(&dir_txt, 48))
                            .color(theme::text())
                            .size(12.0),
                    );
                    if ui
                        .button(if pt {
                            "Escolher pasta…"
                        } else {
                            "Choose folder…"
                        })
                        .clicked()
                    {
                        pick_dir = true;
                    }
                });

                ui.add_space(4.0);
                // Lista de arquivos: centraliza cada linha nome + ✕.
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| {
                        for (i, f) in app.image_batch_files.iter().enumerate() {
                            let name = f
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| f.to_string_lossy().to_string());
                            centered_h_row(ui, ("img_batch_file", i), |ui| {
                                ui.label(
                                    egui::RichText::new(name)
                                        .color(theme::text())
                                        .size(12.0),
                                );
                                if ui
                                    .small_button("\u{e4f6}")
                                    .on_hover_text(if pt {
                                        "Remover"
                                    } else {
                                        "Remove"
                                    })
                                    .clicked()
                                {
                                    remove_at = Some(i);
                                }
                            });
                        }
                    });

                ui.add_space(8.0);
                let convert_label = if pt {
                    format!("Converter {} imagens", n)
                } else {
                    format!("Convert {} images", n)
                };
                centered_h_row(ui, "img_batch_actions", |ui| {
                    if ui.add(theme::accent_button(&convert_label)).clicked() {
                        convert = true;
                    }
                    if ui.add(theme::ghost_button(s_cancel(pt))).clicked() {
                        clear = true;
                    }
                });
            }
        });
    });

    if cfg_dirty {
        app.config.save();
    }
    if pick {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Imagens",
                IMAGES,
            )
            .pick_files()
        {
            if !files.is_empty() {
                if app.image_batch_out_dir.is_none() {
                    app.image_batch_out_dir = files
                        .first()
                        .and_then(|f| f.parent())
                        .map(|p| p.join("imagens_convertidas"));
                }
                app.image_batch_files = files;
            }
        }
    }
    if pick_dir {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            app.image_batch_out_dir = Some(dir);
        }
    }
    if let Some(i) = remove_at {
        if i < app.image_batch_files.len() {
            app.image_batch_files.remove(i);
        }
        if app.image_batch_files.is_empty() {
            app.image_batch_out_dir = None;
        }
    }
    if clear {
        app.image_batch_files.clear();
        app.image_batch_out_dir = None;
    }
    if convert {
        image_batch_run(app);
    }
}

fn s_cancel(pt: bool) -> &'static str {
    if pt {
        "Cancelar"
    } else {
        "Cancel"
    }
}

fn truncate_path(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let tail: String = s.chars().rev().take(max.saturating_sub(1)).collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("…{}", tail)
}

fn image_batch_run(app: &mut App) {
    if app.image_batch_files.is_empty() {
        return;
    }
    app.config.save();
    let files = std::mem::take(&mut app.image_batch_files);
    let out_dir = app
        .image_batch_out_dir
        .take()
        .or_else(|| {
            files
                .first()
                .and_then(|f| f.parent())
                .map(|p| p.join("imagens_convertidas"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from("imagens_convertidas"));
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    let format = app.config.image_format.clone();
    let maxw = app.config.image_max_width;
    let quality = app.config.image_quality;
    let n = files.len();
    let pt = app.config.lang == crate::ui::i18n::Lang::Pt;

    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading(format!("Convertendo 0/{}...", n));
        op.progress = Some(0.0);
    }
    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        let op_cb = op_state.clone();
        let on_progress = move |done: usize, total: usize| {
            if let Ok(mut s) = op_cb.lock() {
                s.phase =
                    DownloadPhase::Downloading(format!("Convertendo {}/{}...", done.min(total), total));
                s.progress = if total == 0 {
                    Some(0.0)
                } else {
                    Some((done as f32 / total as f32).clamp(0.0, 1.0))
                };
            }
        };
        match eng
            .batch_convert_images(files, out_dir.clone(), format, maxw, quality, on_progress)
            .await
        {
            Ok((p, failed)) => {
                let ok = n.saturating_sub(failed.len());
                let summary = crate::download::engine::image_batch_summary(ok, failed.len(), pt);
                let mut op = op_state.lock().unwrap();
                if failed.is_empty() {
                    op.phase = DownloadPhase::Completed(format!(
                        "{}\n{}",
                        p.to_string_lossy(),
                        summary
                    ));
                } else if ok == 0 {
                    op.phase = DownloadPhase::Failed(summary);
                } else {
                    // Sucesso parcial: mostra caminho + resumo honesto de falhas.
                    op.phase = DownloadPhase::Completed(format!(
                        "{}\n{}",
                        p.to_string_lossy(),
                        summary
                    ));
                }
            }
            Err(e) => {
                op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string());
            }
        }
    }));
}

fn pdf_card(app: &mut App, ui: &mut egui::Ui) {
    let pt = app.config.lang == crate::ui::i18n::Lang::Pt;
    let mut merge = false;
    let mut split = false;
    let mut rotate: Option<i32> = None;
    let mut reorder = false;
    let mut compress = false;

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new(if pt { "\u{e23a} Ferramentas de PDF" } else { "\u{e23a} PDF tools" })
                .color(theme::text())
                .size(16.0)
                .family(theme::bold()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::ghost_button(if pt { "\u{e39a} Juntar PDFs" } else { "\u{e39a} Merge PDFs" })).clicked() {
                merge = true;
            }
            if ui.add(theme::ghost_button(if pt { "\u{eae0} Separar páginas" } else { "\u{eae0} Split pages" })).clicked() {
                split = true;
            }
            if ui.add(theme::ghost_button("\u{e036} 90°")).clicked() {
                rotate = Some(90);
            }
            if ui.add(theme::ghost_button("\u{e036} 180°")).clicked() {
                rotate = Some(180);
            }
            if ui.add(theme::ghost_button("\u{e036} 270°")).clicked() {
                rotate = Some(270);
            }
            if ui
                .add(theme::ghost_button(if pt { "\u{e422} Reordenar" } else { "\u{e422} Reorder" }))
                .clicked()
            {
                reorder = true;
            }
            if ui
                .add(theme::ghost_button(if pt { "\u{e958} Comprimir" } else { "\u{e958} Compress" }))
                .clicked()
            {
                compress = true;
            }
        });
        ui.label(
            egui::RichText::new(if pt {
                "Comprimir rasteriza as páginas (bom p/ escaneados; o texto vira imagem)."
            } else {
                "Compress rasterizes pages (good for scans; text becomes image)."
            })
            .color(theme::text_faint())
            .size(12.0),
        );
    });

    if merge {
        pdf_merge_flow(app);
    }
    if split {
        pdf_split_flow(app);
    }
    if let Some(deg) = rotate {
        pdf_rotate_flow(app, deg);
    }
    if reorder {
        if let Some(input) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
            app.pdf_reorder = Some((input, String::new()));
        }
    }
    if compress {
        pdf_compress_flow(app);
    }

    let mut apply: Option<(std::path::PathBuf, String)> = None;
    let mut cancel = false;
    if let Some((path, order)) = app.pdf_reorder.as_mut() {
        egui::Window::new(if pt { "Reordenar páginas" } else { "Reorder pages" })
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(
                    egui::RichText::new(if pt {
                        "Nova ordem das páginas (ex.: 3,1,2 ou 2-5,1):"
                    } else {
                        "New page order (e.g. 3,1,2 or 2-5,1):"
                    })
                    .color(theme::text_muted())
                    .size(12.0),
                );
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(order).hint_text("3,1,2").desired_width(220.0));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::accent_button(if pt { "Aplicar" } else { "Apply" })).clicked()
                        && !order.trim().is_empty()
                    {
                        apply = Some((path.clone(), order.clone()));
                    }
                    if ui.add(theme::ghost_button(if pt { "Cancelar" } else { "Cancel" })).clicked() {
                        cancel = true;
                    }
                });
            });
    }
    if let Some((input, order)) = apply {
        app.pdf_reorder = None;
        let stem = input
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "pdf".to_string());
        let out = input
            .parent()
            .map(|p| p.join(format!("{}_reordenado.pdf", stem)))
            .unwrap_or_else(|| std::path::PathBuf::from("reordenado.pdf"));
        run_pdf_task(app, "Reordenando...", move |eng| {
            Box::pin(async move { eng.reorder_pdf(&input, &out, order).await })
        });
    }
    if cancel {
        app.pdf_reorder = None;
    }
}

fn pdf_compress_flow(app: &mut App) {
    let Some(input) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() else {
        return;
    };
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "pdf".to_string());
    let out = input
        .parent()
        .map(|p| p.join(format!("{}_comprimido.pdf", stem)))
        .unwrap_or_else(|| std::path::PathBuf::from("comprimido.pdf"));
    run_pdf_task(app, "Comprimindo PDF...", move |eng| {
        Box::pin(async move { eng.compress_pdf(&input, &out, 110.0).await })
    });
}

fn pdf_merge_flow(app: &mut App) {
    let Some(files) = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .pick_files()
    else {
        return;
    };
    if files.len() < 2 {
        app.toast("Selecione 2 ou mais PDFs.", true);
        return;
    }
    let Some(mut out) = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .set_file_name("juntado.pdf")
        .save_file()
    else {
        return;
    };
    out.set_extension("pdf");
    run_pdf_task(app, "Juntando PDFs...", move |eng| {
        Box::pin(async move { eng.merge_pdfs(files, &out).await })
    });
}

fn pdf_split_flow(app: &mut App) {
    let Some(input) = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .pick_file()
    else {
        return;
    };
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "pdf".to_string());
    let folder = input
        .parent()
        .map(|p| p.join(format!("{}_paginas", stem)))
        .unwrap_or_else(|| std::path::PathBuf::from("paginas"));
    run_pdf_task(app, "Separando páginas...", move |eng| {
        Box::pin(async move { eng.split_pdf(&input, &folder).await })
    });
}

fn pdf_rotate_flow(app: &mut App, degrees: i32) {
    let Some(input) = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .pick_file()
    else {
        return;
    };
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "pdf".to_string());
    let out = input
        .parent()
        .map(|p| p.join(format!("{}_rot{}.pdf", stem, degrees)))
        .unwrap_or_else(|| std::path::PathBuf::from("rotacionado.pdf"));
    run_pdf_task(app, "Rotacionando...", move |eng| {
        Box::pin(async move { eng.rotate_pdf(&input, &out, degrees).await })
    });
}

fn run_pdf_task<F>(app: &mut App, msg: &str, make: F)
where
    F: FnOnce(
            std::sync::Arc<crate::download::engine::DownloadEngine>,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<std::path::PathBuf, Box<dyn std::error::Error>>> + Send>,
        > + Send
        + 'static,
{
    let engine = app.engine.clone();
    let op_state = app.operation.clone();
    {
        let mut op = op_state.lock().unwrap();
        op.phase = DownloadPhase::Downloading(msg.to_string());
        op.progress = None;
    }
    app.download_task = Some(tokio::spawn(async move {
        let Some(eng) = engine else {
            op_state.lock().unwrap().phase =
                DownloadPhase::Failed("O motor ainda está iniciando. Espere alguns segundos e tente de novo.".to_string());
            return;
        };
        match make(eng).await {
            Ok(p) => {
                op_state.lock().unwrap().phase =
                    DownloadPhase::Completed(p.to_string_lossy().to_string());
            }
            Err(e) => {
                op_state.lock().unwrap().phase = DownloadPhase::Failed(e.to_string());
            }
        }
    }));
}
