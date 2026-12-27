//! Janela para achar o clipe de uma música: no YouTube, só quando a pessoa clica
//! em procurar, ou num arquivo do computador.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{RichText, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::App;
use crate::music::clip::{self, Clip, Refused};
use crate::music::clip_search::{self, Found, Kind};
use crate::ui::i18n::Lang;
use crate::ui::theme;
use crate::ui::widgets::{self, tr};

enum Phase {
    /// Nada foi enviado ainda.
    Ask,
    Searching,
    Choose(Vec<Found>),
    Downloading(f32),
    Done(Clip),
    Failed(String),
}

pub struct Finder {
    track: i64,
    title: String,
    artist: String,
    duration_ms: i64,
    /// Escondida, ela continua baixando.
    visible: bool,
    phase: Arc<Mutex<Phase>>,
    stop: Arc<AtomicBool>,
}

impl Finder {
    fn downloading(&self) -> Option<f32> {
        match *self.phase.lock().unwrap() {
            Phase::Downloading(f) => Some(f),
            _ => None,
        }
    }

    /// Estado novo: o que ainda estiver rodando escreve no antigo, que ninguém lê.
    fn restart(&mut self, phase: Phase) -> (Arc<Mutex<Phase>>, Arc<AtomicBool>) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        self.phase = Arc::new(Mutex::new(phase));
        (self.phase.clone(), self.stop.clone())
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn pt(app: &App) -> bool {
    app.config.lang == Lang::Pt
}

/// Abre para a música atual. Com um download em curso, mostra ele.
pub fn open(app: &mut App) {
    if let Some(f) = app.clip_finder.as_mut().filter(|f| f.downloading().is_some()) {
        f.visible = true;
        return;
    }
    let Some(t) = app.music.current() else { return };
    app.clip_finder = Some(Finder {
        track: t.id,
        title: t.title.clone(),
        artist: t.artist.clone(),
        duration_ms: t.duration_ms,
        visible: true,
        phase: Arc::new(Mutex::new(Phase::Ask)),
        stop: Arc::default(),
    });
}

/// Fecha a janela, se houver uma na tela. Download em curso segue escondido.
pub fn close(app: &mut App) -> bool {
    let Some(f) = app.clip_finder.as_mut().filter(|f| f.visible) else { return false };
    if f.downloading().is_some() {
        f.visible = false;
    } else {
        app.clip_finder = None;
    }
    true
}

/// Quanto já baixou do clipe da música atual.
pub fn progress(app: &App) -> Option<f32> {
    let f = app.clip_finder.as_ref()?;
    (Some(f.track) == app.music.queue.current).then(|| f.downloading())?
}

/// Recebe o clipe baixado. Roda com a janela minimizada também.
pub fn tick(app: &mut App) {
    let Some(f) = &app.clip_finder else { return };
    let clip = match &*f.phase.lock().unwrap() {
        Phase::Done(c) => c.clone(),
        _ => return,
    };
    let (track, title) = (f.track, f.title.clone());
    app.clip_finder = None;
    app.music.link_clip(track, clip.clone());
    if app.config.clip_limit_gb > 0 {
        let n = app.music.trim_clips((app.config.clip_limit_gb as u64) << 30, &clip.path);
        if n > 0 {
            let text = if pt(app) {
                format!("Para abrir espaço, foram para a Lixeira os clipes mais antigos: {n}")
            } else {
                format!("To make room, the oldest videos went to the Recycle Bin: {n}")
            };
            app.toast(text, false);
        }
    }
    if app.music.queue.current == Some(track) && app.player_ui.fullscreen {
        app.music.show_clip(clip);
    } else {
        let text = if pt(app) { format!("O clipe de {title} está pronto") } else { format!("The video for {title} is ready") };
        app.toast(text, false);
    }
}

pub fn pick_file(app: &mut App) {
    let p = pt(app);
    let Some(ffmpeg) = app.engine.as_ref().map(|e| e.ffmpeg_path().to_path_buf()) else {
        return app.toast(tr(p, "O ffmpeg ainda não está pronto.", "ffmpeg isn't ready yet."), true);
    };
    let Some(file) = rfd::FileDialog::new().add_filter(tr(p, "Vídeo", "Video"), clip::EXTENSIONS).pick_file() else {
        return;
    };
    match clip::probe(&ffmpeg, &file) {
        Ok(c) => {
            app.clip_finder = None;
            app.music.show_clip(c);
        }
        Err(e) => {
            let text = match e {
                Refused::NoVideo => tr(p, "Esse arquivo não tem imagem.", "That file has no picture."),
                Refused::NoAudio => tr(p, "Esse vídeo não tem som.", "That video has no sound."),
                Refused::Unreadable => tr(p, "Não foi possível ler esse vídeo.", "Couldn't read that video."),
            };
            app.toast(text, true);
        }
    }
}

fn start_search(app: &mut App, ctx: &egui::Context) {
    // A opção desligada vale mesmo que algum botão escape.
    if !app.config.clip_search {
        return;
    }
    let (Some(engine), Some(f)) = (app.engine.clone(), app.clip_finder.as_mut()) else { return };
    let (phase, _) = f.restart(Phase::Searching);
    let (artist, title, ms, ctx) = (f.artist.clone(), f.title.clone(), f.duration_ms, ctx.clone());
    tokio::spawn(async move {
        let next = match clip_search::search(&engine, &artist, &title, ms).await {
            Ok(list) => Phase::Choose(list),
            Err(e) => Phase::Failed(e),
        };
        *phase.lock().unwrap() = next;
        ctx.request_repaint();
    });
}

fn start_download(app: &mut App, ctx: &egui::Context, id: String) {
    let (Some(engine), Some(f)) = (app.engine.clone(), app.clip_finder.as_mut()) else { return };
    let (phase, stop) = f.restart(Phase::Downloading(0.0));
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let report = |f: f32| {
            *phase.lock().unwrap() = Phase::Downloading(f);
            ctx.request_repaint();
        };
        let result = engine.fetch_clip(&id, &clip_search::dir(), stop, report).await;
        let next = match result {
            Ok(file) => {
                let ffmpeg = engine.ffmpeg_path().to_path_buf();
                let probed = tokio::task::spawn_blocking(move || clip::probe(&ffmpeg, &file)).await;
                match probed {
                    Ok(Ok(c)) => Phase::Done(c),
                    _ => Phase::Failed("O vídeo baixado não pôde ser lido.".into()),
                }
            }
            Err(e) => Phase::Failed(e),
        };
        *phase.lock().unwrap() = next;
        ctx.request_repaint();
    });
}

enum Act {
    Search,
    File,
    Unlink,
    Keep(bool),
    Download(String),
    Browse(String),
    Cancel,
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    let p = pt(app);
    let known = app.music.known_clip().map(|c| c.path.clone());
    let online = app.config.clip_search;
    let mut kept = app.music.clip_kept();
    let limited = app.config.clip_limit_gb > 0;
    let ready = app.engine.is_some();
    let Some(f) = app.clip_finder.as_ref().filter(|f| f.visible) else { return };
    let current = app.music.queue.current == Some(f.track);
    let mut act = None;
    let mut open = true;
    let width = (ctx.content_rect().width() - 60.0).clamp(280.0, 520.0);
    egui::Window::new(tr(p, "Clipe da música", "Song video"))
        .id(egui::Id::unique("clip_finder"))
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_width(width);
            let sent = clip_search::query(&f.artist, &f.title);
            ui.add(egui::Label::new(theme::title(&clip_search::name(&f.artist, &f.title), 17.0)).truncate());
            ui.add_space(6.0);
            match &*f.phase.lock().unwrap() {
                Phase::Ask => {
                    if known.as_ref().is_some_and(|k| !k.exists()) {
                        let t = tr(p, "O vídeo ligado a esta música não está mais no lugar.", "The video linked to this song is no longer there.");
                        ui.colored_label(theme::danger(), t);
                    }
                    if online {
                        note(ui, &if p {
                            format!("Procurar envia ao YouTube o texto “{sent}”, e ele vê o endereço IP desta conexão e o vídeo que você baixar. Nada é enviado antes de você clicar. Depois de baixado, o clipe toca sem internet.")
                        } else {
                            format!("Searching sends the text “{sent}” to YouTube, which also sees this connection's IP address and the video you download. Nothing is sent until you click. Once downloaded, the video plays offline.")
                        });
                    } else {
                        note(ui, tr(p, "A busca no YouTube está desligada em Configurações > Música e celular.", "YouTube search is turned off in Settings > Music and phone."));
                    }
                    sources(ui, p, online && ready, tr(p, "Procurar no YouTube", "Search YouTube"), &mut act);
                    if known.is_some() && current {
                        ui.add_space(6.0);
                        if limited && known.as_ref().is_some_and(|k| clip_search::is_ours(k)) {
                            let label = tr(p, "Manter este clipe quando faltar espaço", "Keep this video when space runs out");
                            if theme::check(ui, &mut kept, label).changed() {
                                act = Some(Act::Keep(kept));
                            }
                            ui.add_space(6.0);
                        }
                        let tip = tr(p, "Se o app baixou o vídeo, ele vai para a Lixeira. Um arquivo seu não é apagado.", "If the app downloaded the video, it goes to the Recycle Bin. Your own file is never deleted.");
                        if ui.add(theme::ghost_button(tr(p, "Tirar o clipe desta música", "Remove this song's video"))).on_hover_text(tip).clicked() {
                            act = Some(Act::Unlink);
                        }
                    }
                }
                Phase::Searching => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().color(theme::accent_text()));
                        ui.label(tr(p, "Procurando no YouTube…", "Searching YouTube…"));
                    });
                }
                Phase::Choose(list) if list.is_empty() => {
                    note(ui, tr(p, "Nenhum vídeo parecido com esta música.", "No video looks like this song."));
                    sources(ui, p, online && ready, tr(p, "Procurar de novo", "Search again"), &mut act);
                }
                Phase::Choose(list) => {
                    note(ui, tr(p, "Escolha o vídeo certo. Ele será baixado em até 720p.", "Pick the right video. It will be downloaded in up to 720p."));
                    let max = (ui.ctx().content_rect().height() - 220.0).clamp(120.0, 420.0);
                    egui::ScrollArea::vertical().max_height(max).show(ui, |ui| {
                        list.iter().for_each(|v| result_row(ui, p, v, &mut act));
                    });
                    ui.add_space(6.0);
                    if ui.add(theme::ghost_button(tr(p, "Escolher do computador", "Choose from computer"))).clicked() {
                        act = Some(Act::File);
                    }
                }
                Phase::Downloading(done) => {
                    ui.add(egui::ProgressBar::new(*done).show_percentage().fill(theme::accent()));
                    note(ui, tr(p, "A música continua tocando. Pode fechar esta janela: o download segue.", "The song keeps playing. You can close this window: the download goes on."));
                    if ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                        act = Some(Act::Cancel);
                    }
                }
                Phase::Done(_) => {}
                Phase::Failed(e) => {
                    ui.add(egui::Label::new(RichText::new(e).color(theme::danger())).wrap());
                    ui.add_space(6.0);
                    sources(ui, p, online && ready, tr(p, "Procurar de novo", "Search again"), &mut act);
                }
            }
        });
    if !open {
        close(app);
    }
    match act {
        Some(Act::Search) => start_search(app, ctx),
        Some(Act::File) => {
            // A escolha vale para a música que está na tela.
            if current {
                pick_file(app);
            } else {
                app.clip_finder = None;
            }
        }
        Some(Act::Unlink) => {
            app.clip_finder = None;
            app.music.forget_clip();
        }
        Some(Act::Keep(keep)) => app.music.keep_clip(keep),
        Some(Act::Download(id)) => start_download(app, ctx, id),
        Some(Act::Browse(url)) => {
            open::that(url).ok();
        }
        Some(Act::Cancel) => app.clip_finder = None,
        None => {}
    }
}

fn sources(ui: &mut Ui, p: bool, can_search: bool, label: &str, act: &mut Option<Act>) {
    ui.horizontal_wrapped(|ui| {
        let search = theme::accent_button(&format!("{}  {label}", ic::MAGNIFYING_GLASS));
        if ui.add_enabled(can_search, search).clicked() {
            *act = Some(Act::Search);
        }
        let file = format!("{}  {}", ic::FOLDER_OPEN, tr(p, "Escolher do computador", "Choose from computer"));
        if ui.add(theme::ghost_button(&file)).clicked() {
            *act = Some(Act::File);
        }
    });
}

fn result_row(ui: &mut Ui, p: bool, v: &Found, act: &mut Option<Act>) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 150.0).max(100.0);
        ui.allocate_ui(vec2(w, 40.0), |ui| {
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(&v.title).truncate()).on_hover_text(&v.title);
                let kind = match v.kind {
                    Kind::Clip => tr(p, ", clipe", ", music video"),
                    Kind::Unknown => "",
                    Kind::Live => tr(p, ", ao vivo", ", live"),
                    Kind::Lyrics => tr(p, ", com letra", ", lyrics"),
                    Kind::Still => tr(p, ", só a capa", ", cover only"),
                };
                let info = format!("{}, {}{kind}", widgets::clock(v.duration_ms.max(0) as u64), v.channel);
                ui.add(egui::Label::new(RichText::new(info).size(12.0).color(theme::text_muted())).truncate());
            });
        });
        if theme::icon_button(ui, ic::ARROW_SQUARE_OUT, 17.0, false, tr(p, "Ver no navegador", "Watch in the browser")).clicked() {
            *act = Some(Act::Browse(v.url()));
        }
        if ui.add(theme::accent_button(tr(p, "Baixar", "Download"))).clicked() {
            *act = Some(Act::Download(v.id.clone()));
        }
    });
    ui.add_space(4.0);
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).size(13.0).color(theme::text_muted())).wrap());
    ui.add_space(6.0);
}

// -------------------------------------------------------------- configurações

#[derive(Default)]
pub struct Usage {
    read_at: Option<Instant>,
    count: usize,
    bytes: u64,
    confirming: bool,
}

pub fn settings_card(app: &mut App, ui: &mut Ui) {
    let p = pt(app);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::section_label(ui, tr(p, "Clipes", "Music videos"));
        let label = tr(p, "Permitir procurar clipes no YouTube", "Allow searching YouTube for videos");
        if theme::check(ui, &mut app.config.clip_search, label).changed() {
            app.config.save();
        }
        note(ui, tr(
            p,
            "A busca só acontece quando você clica em procurar, nunca ao ouvir. Desligada, só vale vídeo do computador, e os clipes já baixados continuam tocando.",
            "A search only happens when you click search, never while listening. Turned off, only videos on this computer can be used, and downloaded ones keep playing.",
        ));
        ui.label(tr(p, "Espaço para os clipes baixados", "Space for downloaded videos"));
        ui.horizontal_wrapped(|ui| {
            for gb in [1, 2, 5, 0] {
                let label = if gb == 0 { tr(p, "Sem limite", "No limit").to_string() } else { format!("{gb} GB") };
                if ui.add(theme::choice(label, app.config.clip_limit_gb == gb)).clicked() {
                    app.config.clip_limit_gb = gb;
                    app.config.save();
                }
            }
        });
        if app.config.clip_limit_gb > 0 {
            note(ui, tr(
                p,
                "Conferido a cada clipe baixado: os vistos há mais tempo vão para a Lixeira. Dá para manter um clipe na janela dele.",
                "Checked on each download: the ones watched longest ago go to the Recycle Bin. You can keep a video from its own window.",
            ));
        }
        let u = &mut app.clip_usage;
        if u.read_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            (u.count, u.bytes) = clip_search::usage();
            u.read_at = Some(Instant::now());
        }
        if u.count == 0 {
            u.confirming = false;
            note(ui, tr(p, "Nenhum clipe baixado.", "No downloaded videos."));
            return;
        }
        let size = crate::download::engine::format_size(u.bytes as i64);
        note(ui, &if p { format!("Baixados: {} ({size})", u.count) } else { format!("Downloaded: {} ({size})", u.count) });
        let mut clear = false;
        ui.horizontal_wrapped(|ui| {
            if !u.confirming {
                u.confirming = ui.add(theme::ghost_button(tr(p, "Apagar clipes baixados", "Delete downloaded videos"))).clicked();
                return;
            }
            ui.label(tr(p, "Mandar todos para a Lixeira?", "Send them all to the Recycle Bin?"));
            clear = ui.add(theme::accent_button(tr(p, "Apagar", "Delete"))).clicked();
            if clear || ui.add(theme::ghost_button(tr(p, "Cancelar", "Cancel"))).clicked() {
                u.confirming = false;
            }
        });
        if clear {
            app.music.forget_downloaded_clips();
        }
    });
}

#[cfg(test)]
impl Finder {
    pub fn show_results(&mut self, list: Vec<Found>) {
        self.restart(Phase::Choose(list));
    }
    pub fn show_progress(&mut self, f: f32) {
        self.restart(Phase::Downloading(f));
    }
    pub fn finish(&mut self, c: Clip) {
        self.restart(Phase::Done(c));
    }
    pub fn asked_nothing(&self) -> bool {
        matches!(*self.phase.lock().unwrap(), Phase::Ask)
    }
}
