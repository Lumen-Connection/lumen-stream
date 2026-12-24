use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::settings::Config;
use crate::db::database::Database;

use crate::ui::tag_editor::TagEditState;
use crate::download::engine::{DownloadEngine, VideoPreview};
use crate::queue::Queue;
use crate::ui::dashboard;

pub struct App {
    pub music: crate::music::Music,
    pub lib: crate::ui::library_tab::LibraryUi,
    pub recap: crate::ui::recap_tab::RecapUi,
    pub player_ui: crate::ui::player_ui::PlayerUi,
    pub clip_finder: Option<crate::ui::clip_finder::Finder>,
    pub clip_usage: crate::ui::clip_finder::Usage,
    pub appearance: crate::ui::appearance::AppearanceUi,
    pub settings_section: crate::ui::settings_tab::Section,
    pub sync: Option<crate::sync::SyncServer>,
    pub sync_error: Option<String>,
    pub devices: Vec<crate::music::library::Device>,
    devices_epoch: u64,
    /// A capa borrada está pintada atrás da interface neste quadro.
    pub backdrop: bool,
    pub active_tab: Tab,
    pub music_url: String,
    pub video_url: String,
    pub operation: Arc<Mutex<DownloadOperation>>,
    pub db: Database,
    pub config: Config,
    pub engine: Option<Arc<DownloadEngine>>,
    pub download_task: Option<tokio::task::JoinHandle<()>>,
    pub update_status: Arc<Mutex<UpdateStatus>>,
    pub queue: Queue,
    pub batch_input: String,
    pub batch_media_type: MediaType,
    pub batch_format: String,
    pub batch_quality: String,
    pub history_search: String,
    pub history_format_filter: String,
    pub thumb_texture: Option<egui::TextureHandle>,
    pub thumb_key: Option<String>,
    pub folder_edit: Option<(i64, String)>,
    pub clip_suggest: Option<String>,
    clip_seen: String,
    clip_last_check: std::time::Instant,
    pub batch_convert: Vec<std::path::PathBuf>,
    pub batch_convert_format: String,
    /// Seleção da card "Imagens em lote" (revisão antes de converter).
    pub image_batch_files: Vec<std::path::PathBuf>,
    pub image_batch_out_dir: Option<std::path::PathBuf>,
    pub toasts: Vec<Toast>,
    last_signaled: Option<String>,
    pub toast_queue: Arc<Mutex<Vec<(String, bool)>>>,
    pub inspector: Arc<Mutex<InspectorState>>,
    pub info_window: Arc<Mutex<Option<(String, String)>>>,
    pub qr_window: Option<(String, egui::TextureHandle)>,
    pub pdf_reorder: Option<(PathBuf, String)>,
    pub tag_editor: Option<TagEditState>,
    pub batch: crate::ui::batch::BatchUi,
    /// Fechando de verdade, e não indo para a bandeja.
    pub quitting: bool,
    /// Existe enquanto a janela está escondida na bandeja.
    pub tray: Option<crate::tray::Tray>,
    pub mini: bool,
    pub mini_open: bool,
    /// Onde o mini player abriu.
    pub mini_at: Option<(f32, f32)>,
    pub outputs: crate::ui::sound_card::Outputs,
    pub news: crate::ui::news::NewsUi,
    pub backup: crate::ui::backup_ui::BackupUi,
    /// LRC gerado, em revisão antes de virar o `.lrc` da música.
    pub lrc_draft: Option<crate::ui::lrc_editor::LrcDraft>,
    pub lrc_incoming: crate::ui::lrc_editor::Incoming,
    /// Letra colada no Converter para sincronizar com a transcrição.
    pub pasted_lyrics: String,
    bpm_result: Arc<Mutex<Option<u32>>>,
    pub history_fav_only: bool,
    pub history_tag_edit: Option<(i64, String)>,
    pub home_edit: bool,
    pub selected: std::collections::HashSet<i64>,
    /// Aba "Sincronizar Jogos": jogo escolhido e ids do histórico marcados.
    pub selected_game: Option<crate::games::GameTarget>,
    pub game_sync_selected: std::collections::HashSet<i64>,
    pub orphans: Option<Vec<PathBuf>>,
    pub fullscreen: bool,
    /// Estava maximizada ao entrar em tela cheia.
    restore_maximized: bool,
    /// Até quando o tamanho da janela ainda está mudando por causa da tela cheia.
    window_settle: std::time::Instant,
    pub last_download: Option<(String, MediaType)>,
    pub pending_clear: Option<String>,
    /// Confirmação de exclusão de um item do histórico: (id, título, caminho).
    pub pending_delete: Option<(i64, String, String)>,
    /// Confirmação de exclusão de uma pasta rastreada: (id, nome, caminho).
    pub pending_delete_folder: Option<(i64, String, String)>,
    queue_sig: u64,
    pub detached: Vec<Tab>,
    pub wm_preview_video: Option<PathBuf>,
    pub wm_preview_tex: Option<egui::TextureHandle>,
    pub wm_preview_sig: String,
    pub wm_preview_busy: bool,
    wm_preview_ready: Arc<Mutex<Option<PathBuf>>>,
    pub deps_status: Arc<Mutex<Vec<(String, String)>>>,
    pub deps_requested: bool,
    pub cmd_palette_open: bool,
    pub cmd_query: String,
    /// Linha marcada na busca.
    pub cmd_at: usize,
    pub repair: crate::ui::repair_ui::RepairUi,
    pub restyle: bool,
    /// Tema do sistema, para o modo "Sistema".
    system_dark: bool,
    /// Cor viva da capa tocando (só quando a opção está ligada).
    pub cover_accent: Option<egui::Color32>,
    pub brand_texture: Option<egui::TextureHandle>,
    pub wordmark_texture: Option<egui::TextureHandle>,
    pub connection_texture: Option<egui::TextureHandle>,
    pub gallery_textures: HashMap<PathBuf, egui::TextureHandle>,
    pub thumb_textures: HashMap<String, egui::TextureHandle>,
    thumb_ready: Arc<Mutex<Vec<(String, PathBuf)>>>,
    thumb_inflight: std::collections::HashSet<String>,
    engine_holder: Arc<Mutex<Option<DownloadEngine>>>,
    engine_spawned: Arc<AtomicBool>,
    /// Erro da inicialização do motor (download do yt-dlp/ffmpeg). Sem isso a
    /// tela de carregamento ficava para sempre quando, p.ex., não há internet
    /// no primeiro uso — o erro ia para o stderr, invisível num app de janela.
    engine_error: Arc<Mutex<Option<String>>>,
    /// Estado do autoatualizador do próprio app (ver crate::updater).
    pub app_update: Arc<Mutex<crate::updater::UpdateState>>,
    /// Aviso de nova versão fechado nesta sessão (volta na próxima abertura).
    pub update_banner_closed: bool,
    style_set: bool,
    update_checked: bool,
    pub config_dirty: bool,
    pub live_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub live_started: Option<std::time::Instant>,
    /// Cache do histórico ativo. Recarregado só quando a época de escrita muda
    /// (ver crate::db::database::history_epoch), em vez de consultar o SQLite a
    /// cada frame na thread da UI.
    history_cache: Vec<crate::db::database::HistoryEntry>,
    history_cache_epoch: u64,
    /// Cache das pastas rastreadas, com a mesma estratégia de época.
    folders_cache: Vec<crate::db::database::FolderEntry>,
    folders_cache_epoch: u64,
    /// Último `monitor_size` visto (pontos). Não persistido: serve para
    /// detectar troca de monitor com o app aberto ou no primeiro frame.
    last_monitor_size: Option<(f32, f32)>,
    /// Tamanho enviado via `InnerSize` e até quando ignorar persistência, para
    /// o SO aplicar o comando antes de `persist_window_size` gravar o valor velho.
    pending_window_size: Option<(f32, f32, std::time::Instant)>,
}

/// O que o botão "Desfazer" de um aviso desfaz.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    History(i64),
    /// Uma edição em lote, pelo número dela.
    Batch(i64),
    /// Uma correção de artista e o valor que ela tinha.
    Artist { name: String, kind: &'static str, before: Option<String> },
    /// A ordem que uma playlist tinha.
    Order(i64, Vec<i64>),
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub created: std::time::Instant,
    pub undo: Option<Undo>,
}

#[derive(Default)]
pub struct InspectorState {
    pub open: bool,
    pub loading: bool,
    pub url: String,
    pub rows: Vec<crate::download::engine::FormatRow>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tab {
    Home,
    Music,
    Video,
    Converter,
    Queue,
    Songs,
    Liked,
    Playlists,
    Folders,
    Games,
    Cloud,
    Achievements,
    Settings,
    Help,
    /// Sem lugar na barra lateral: chega-se pelo Início ou pela paleta.
    Recap,
}

/// Ordem canônica das abas na barra lateral — fonte única usada pela navegação
/// por atalho (Ctrl+Tab).
pub const TAB_ORDER: [Tab; 14] = [
    Tab::Home,
    Tab::Music,
    Tab::Video,
    Tab::Queue,
    Tab::Songs,
    Tab::Liked,
    Tab::Playlists,
    Tab::Converter,
    Tab::Folders,
    Tab::Games,
    Tab::Cloud,
    Tab::Achievements,
    Tab::Settings,
    Tab::Help,
];

impl Tab {
    pub fn id(&self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Music => "music",
            Tab::Video => "video",
            Tab::Converter => "converter",
            Tab::Queue => "queue",
            Tab::Songs => "songs",
            Tab::Liked => "liked",
            Tab::Playlists => "playlists",
            Tab::Folders => "folders",
            Tab::Games => "games",
            Tab::Cloud => "cloud",
            Tab::Achievements => "achievements",
            Tab::Settings => "settings",
            Tab::Help => "help",
            Tab::Recap => "recap",
        }
    }
    /// Abas disponíveis nesta plataforma. A aba Nuvem é exclusiva do Windows
    /// (o fluxo assume apps de sincronização com letra de unidade/pastas do
    /// Windows) — no Linux ela sai da navegação.
    pub fn visible(&self) -> bool {
        !(cfg!(target_os = "linux") && matches!(self, Tab::Cloud))
    }

    pub fn from_id(s: &str) -> Tab {
        let tab = match s {
            "music" => Tab::Music,
            "video" => Tab::Video,
            "converter" => Tab::Converter,
            "queue" => Tab::Queue,
            "songs" => Tab::Songs,
            "liked" => Tab::Liked,
            "playlists" => Tab::Playlists,
            "folders" => Tab::Folders,
            "gallery" => Tab::Video,
            "games" => Tab::Games,
            "cloud" => Tab::Cloud,
            "stats" => Tab::Settings,
            "achievements" => Tab::Achievements,
            "settings" => Tab::Settings,
            "help" => Tab::Help,
            "recap" => Tab::Recap,
            _ => Tab::Home,
        };
        if tab.visible() {
            tab
        } else {
            Tab::Home
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum UpdateStatus {
    Idle,
    Running,
    Done(String),
    Error(String),
}

pub struct DownloadOperation {
    pub phase: DownloadPhase,
    pub url: String,
    pub title: String,
    pub file_name: String,
    pub folder_path: PathBuf,
    pub subfolder_name: String,
    pub create_subfolder: bool,
    pub media_type: MediaType,
    pub output_format: String,
    pub quality: String,
    pub source_file: PathBuf,
    pub progress: Option<f32>,
    pub preview: Option<VideoPreview>,
    pub clip_enabled: bool,
    pub clip_start: String,
    pub clip_end: String,
    pub max_height: Option<u32>,
    pub convert_preset: String,
    pub live_from_start: bool,
    pub is_live: bool,
    pub live_bytes: u64,
    /// Estágio honesto (download / pós-processamento / transcode).
    pub stage: crate::download::engine::Stage,
}

#[derive(Clone, PartialEq)]
pub enum DownloadPhase {
    Idle,
    Fetching,
    Configuring,
    Downloading(String),
    Completed(String),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MediaType {
    Music,
    Video,
    Convert,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut config = Config::load();
        let db = Database::open(&config.db_path());
        db.purge_old_trash(30);

        // Migração de rebrand: renomeia a pasta de downloads "LumenDownloader" →
        // "LumenStream" uma única vez, reescrevendo os caminhos do histórico para
        // os arquivos continuarem localizáveis. Best-effort: qualquer falha deixa
        // tudo como estava (a pasta antiga continua funcionando).
        if config.default_download_dir.file_name().and_then(|n| n.to_str()) == Some("LumenDownloader")
        {
            let old_dir = config.default_download_dir.clone();
            let new_dir = old_dir.with_file_name("LumenStream");
            if old_dir.exists()
                && !new_dir.exists()
                && std::fs::rename(&old_dir, &new_dir).is_ok()
            {
                db.rewrite_path_prefix(&old_dir.to_string_lossy(), &new_dir.to_string_lossy());
                config.default_download_dir = new_dir;
                config.save();
            }
        }

        let engine_holder: Arc<Mutex<Option<DownloadEngine>>> = Arc::new(Mutex::new(None));

        let operation = Arc::new(Mutex::new(DownloadOperation {
            phase: DownloadPhase::Idle,
            url: String::new(),
            title: String::new(),
            file_name: String::new(),
            folder_path: config.default_download_dir.clone(),
            subfolder_name: String::new(),
            create_subfolder: false,
            media_type: MediaType::Music,
            output_format: String::new(),
            quality: String::from("best"),
            source_file: PathBuf::new(),
            progress: None,
            preview: None,
            clip_enabled: false,
            clip_start: String::new(),
            clip_end: String::new(),
            max_height: None,
            convert_preset: String::new(),
            live_from_start: false,
            is_live: false,
            live_bytes: 0,
            stage: crate::download::engine::Stage::Downloading,
        }));

        let batch_format = config.video_format.clone();
        let batch_quality = config.quality.clone();

        let mut queue = Queue::new();
        queue.load(&Self::queue_path());

        // Sem conseguir abrir o banco, o resto do app ainda serve: a biblioteca
        // fica em memória e o erro vai para o log.
        let mut music = crate::music::Music::new(config.db_path(), ctx).unwrap_or_else(|e| {
            crate::applog::error(&format!("biblioteca de música: {e}"));
            crate::music::Music::new(":memory:".into(), ctx).expect("SQLite em memória")
        });
        music.set_sound(config.sound.live());
        music.set_fresh_shuffle(config.fresh_shuffle);
        music.measure_new = config.analyze;
        music.set_device(Some(config.output_device.clone()).filter(|d| !d.is_empty()));
        let news = crate::ui::news::at_start(&mut config);
        if !config.music_folders.is_empty() {
            music.start_scan(config.music_folders.clone(), ctx);
        }

        let mut app = App {
            music,
            lib: Default::default(),
            recap: Default::default(),
            player_ui: Default::default(),
            clip_finder: None,
            clip_usage: Default::default(),
            appearance: Default::default(),
            settings_section: Default::default(),
            sync: None,
            sync_error: None,
            devices: Vec::new(),
            devices_epoch: u64::MAX,
            backdrop: false,
            active_tab: Tab::from_id(&config.last_tab),
            music_url: String::new(),
            video_url: String::new(),
            operation,
            db,
            config,
            engine: None,
            download_task: None,
            update_status: Arc::new(Mutex::new(UpdateStatus::Idle)),
            queue,
            batch_input: String::new(),
            batch_media_type: MediaType::Video,
            batch_format,
            batch_quality,
            history_search: String::new(),
            history_format_filter: String::new(),
            thumb_texture: None,
            thumb_key: None,
            folder_edit: None,
            clip_suggest: None,
            clip_seen: String::new(),
            clip_last_check: std::time::Instant::now(),
            batch_convert: Vec::new(),
            batch_convert_format: String::new(),
            image_batch_files: Vec::new(),
            image_batch_out_dir: None,
            toasts: Vec::new(),
            last_signaled: None,
            toast_queue: Arc::new(Mutex::new(Vec::new())),
            inspector: Arc::new(Mutex::new(InspectorState::default())),
            info_window: Arc::new(Mutex::new(None)),
            qr_window: None,
            brand_texture: None,
            wordmark_texture: None,
            connection_texture: None,
            pdf_reorder: None,
            tag_editor: None,
            batch: Default::default(),
            quitting: false,
            tray: None,
            mini: false,
            mini_open: false,
            mini_at: None,
            outputs: Default::default(),
            news,
            backup: Default::default(),
            lrc_draft: None,
            lrc_incoming: Arc::default(),
            pasted_lyrics: String::new(),
            bpm_result: Arc::new(Mutex::new(None)),
            history_fav_only: false,
            history_tag_edit: None,
            home_edit: false,
            selected: std::collections::HashSet::new(),
            selected_game: None,
            game_sync_selected: std::collections::HashSet::new(),
            orphans: None,
            fullscreen: false,
            restore_maximized: false,
            window_settle: std::time::Instant::now(),
            last_download: None,
            pending_clear: None,
            pending_delete: None,
            pending_delete_folder: None,
            queue_sig: 0,
            detached: Vec::new(),
            wm_preview_video: None,
            wm_preview_tex: None,
            wm_preview_sig: String::new(),
            wm_preview_busy: false,
            wm_preview_ready: Arc::new(Mutex::new(None)),
            deps_status: Arc::new(Mutex::new(Vec::new())),
            deps_requested: false,
            cmd_palette_open: false,
            cmd_query: String::new(),
            cmd_at: 0,
            repair: Default::default(),
            restyle: false,
            system_dark: true,
            cover_accent: None,
            gallery_textures: HashMap::new(),
            thumb_textures: HashMap::new(),
            thumb_ready: Arc::new(Mutex::new(Vec::new())),
            thumb_inflight: std::collections::HashSet::new(),
            engine_holder,
            engine_spawned: Arc::new(AtomicBool::new(false)),
            engine_error: Arc::new(Mutex::new(None)),
            app_update: Arc::new(Mutex::new(crate::updater::UpdateState::Idle)),
            update_banner_closed: false,
            style_set: false,
            update_checked: false,
            config_dirty: false,
            live_stop: None,
            live_started: None,
            // u64::MAX força a primeira carga em ambos os caches (nenhuma época
            // real de escrita chega a esse valor).
            history_cache: Vec::new(),
            history_cache_epoch: u64::MAX,
            folders_cache: Vec::new(),
            folders_cache_epoch: u64::MAX,
            last_monitor_size: None,
            pending_window_size: None,
        };
        app.update_sync(ctx);
        app
    }

    /// Cor de um painel: translúcida quando há capa borrada atrás dele.
    pub fn surface(&self, c: egui::Color32) -> egui::Color32 {
        if !self.backdrop {
            return c;
        }
        // Com o amarelo aberto atrás, os painéis precisam ser quase sólidos para se ler.
        let solid = self.skin() == Some(crate::ui::skins::Skin::NightCity);
        c.gamma_multiply(if solid { 0.92 } else { 0.55 })
    }

    /// Vai para uma aba pela navegação: sempre na página inicial dela.
    pub fn go(&mut self, tab: Tab) {
        self.active_tab = tab;
        self.lib.open_playlist = None;
        self.lib.open_smart = None;
        self.lib.open_rule = None;
        self.lib.care.open = false;
        self.lib.care.list = None;
        self.lib.group = None;
        self.lib.search.clear();
        self.lib.selected.clear();
        self.player_ui.fullscreen = false;
    }

    /// Tela cheia da janela. Maximizada, a janela sem moldura continua presa à área
    /// de trabalho (o winit desconta a barra de tarefas mesmo em tela cheia) e
    /// sobrava uma faixa preta: por isso ela deixa de ser maximizada antes e volta
    /// depois.
    pub fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        use egui::ViewportCommand as Cmd;
        if on == self.fullscreen {
            return;
        }
        self.fullscreen = on;
        if on {
            self.restore_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if self.restore_maximized {
                ctx.send_viewport_cmd(Cmd::Maximized(false));
            }
            ctx.send_viewport_cmd(Cmd::Fullscreen(true));
        } else {
            ctx.send_viewport_cmd(Cmd::Fullscreen(false));
            if std::mem::take(&mut self.restore_maximized) {
                ctx.send_viewport_cmd(Cmd::Maximized(true));
            }
        }
        // Na passagem a janela tem tamanhos que não são os escolhidos pela pessoa.
        self.window_settle = std::time::Instant::now() + std::time::Duration::from_secs(1);
    }

    /// Liga ou desliga o servidor do celular conforme a configuração.
    pub fn update_sync(&mut self, ctx: &egui::Context) {
        self.sync_error = None;
        if !self.config.sync_enabled {
            self.sync = None;
        } else if self.sync.is_none() {
            let wake = ctx.clone();
            let started = crate::sync::SyncServer::start(&self.config.db_path(), move |changed| {
                if changed {
                    crate::music::library::bump();
                }
                wake.request_repaint();
            });
            match started {
                Ok(s) => {
                    s.share_history(self.config.sync_history);
                    self.sync = Some(s);
                }
                Err(e) => {
                    crate::applog::error(&format!("sincronização: {e}"));
                    self.sync_error = Some(e);
                }
            }
        }
    }

    pub fn refresh_devices(&mut self) {
        self.devices = self.music.lib.devices();
    }

    /// Tudo que anda sem depender da tela: música, fila de downloads, celular.
    /// Fechar a janela, com a opção ligada, só a esconde.
    fn tray_tick(&mut self, ctx: &egui::Context) {
        use crate::tray::{Act, Shown, Tray};
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && self.config.close_to_tray && !self.quitting && self.tray.is_none() {
            match Tray::new(ctx, &crate::paths::data_dir(), pt) {
                Ok(t) => {
                    self.tray = Some(t);
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    self.music.save();
                    if !std::mem::replace(&mut self.config.tray_told, true) {
                        self.config.save();
                        crate::notify::send(
                            if pt { "Continua tocando na bandeja" } else { "Still playing in the tray" },
                            if pt {
                                "Clique no ícone perto do relógio para voltar. Para sair, use o botão direito nele."
                            } else {
                                "Click the icon near the clock to come back. To quit, right-click it."
                            },
                        );
                    }
                }
                // Sem bandeja, fechar é fechar.
                Err(e) => crate::applog::error(&format!("bandeja: {e}")),
            }
        }
        let Some(tray) = &mut self.tray else { return };
        let title = self.music.current().map(|t| crate::ui::widgets::track_line(t)).unwrap_or_default();
        tray.show(Shown { title, playing: self.music.is_playing() });
        for act in tray.take() {
            match act {
                Act::Show => crate::ui::mini::show_main(self, ctx),
                Act::Toggle => self.music.toggle(),
                Act::Next => self.music.next(),
                Act::Previous => self.music.prev(),
                Act::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn background(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let ffmpeg = self.engine.as_ref().map(|e| e.ffmpeg_path().to_path_buf());
        self.music.tick(ctx, ffmpeg.as_deref(), self.config.auto_library);
        self.music.attach_media(frame, ctx);
        crate::ui::clip_finder::tick(self);
        crate::ui::batch::tick(self, ctx);
        crate::ui::care_ui::tick(self);
        crate::sync::remote::tick(self);
        self.pump_queue();
        self.tray_tick(ctx);

        if self.config.accent_from_cover {
            let art = self.music.current().map(crate::music::art);
            let cover = art.and_then(|a| self.music.covers.get(&a)).and_then(|c| c.accent);
            // `None` também é "ainda carregando": mantém a cor até a próxima chegar.
            if cover.is_some() && cover != self.cover_accent {
                self.cover_accent = cover;
                self.restyle = true;
            }
        }

        let epoch = crate::music::library::epoch();
        if self.devices_epoch != epoch {
            self.devices_epoch = epoch;
            self.refresh_devices();
        }
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        for name in self.sync.as_ref().map(|s| s.take_paired()).unwrap_or_default() {
            self.refresh_devices();
            self.toast(if pt { format!("{name} pareado") } else { format!("{name} paired") }, false);
        }
        use crate::music::Notice;
        for n in self.music.take_notices() {
            let (text, error) = match n {
                Notice::Playback { title, error } => {
                    crate::applog::error(&format!("tocar {title}: {error}"));
                    (if pt { format!("Não foi possível tocar {title}") } else { format!("Couldn't play {title}") }, true)
                }
                Notice::GaveUp if pt => ("Várias músicas seguidas falharam. O disco delas está conectado?".into(), true),
                Notice::GaveUp => ("Several songs failed in a row. Is their drive connected?".into(), true),
                Notice::Imported(i) if pt => (
                    format!("Trouxe do Lumen Music: {} músicas e {} playlists", i.tracks, i.playlists),
                    false,
                ),
                Notice::Imported(i) => (
                    format!("Brought from Lumen Music: {} songs and {} playlists", i.tracks, i.playlists),
                    false,
                ),
                Notice::ImportFailed(e) if pt => (format!("Não consegui ler o Lumen Music: {e}"), true),
                Notice::ImportFailed(e) => (format!("Couldn't read Lumen Music: {e}"), true),
            };
            self.toast(text, error);
        }
    }

    /// Salva a configuração assim que o botão do mouse soltar.
    pub fn save_soon(&mut self) {
        self.config_dirty = true;
    }

    /// Sinaliza para a gravação de live parar e finalizar (remuxar o já baixado).
    pub fn stop_live_recording(&mut self) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let (bytes, folder, file_name) = self
            .operation
            .lock()
            .map(|o| (o.live_bytes, o.folder_path.clone(), o.file_name.clone()))
            .unwrap_or_default();
        // Confere no disco (fonte da verdade) — o contador da UI pode atrasar.
        let disk = std::path::Path::new(&file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|stem| crate::download::engine::part_bytes(&folder, stem))
            .unwrap_or(0);
        if bytes == 0 && disk == 0 {
            self.toast(
                if pt {
                    "A gravação ainda não começou — aguarde o tamanho começar a subir."
                } else {
                    "Recording hasn't started yet — wait for the size to grow."
                },
                true,
            );
            return;
        }
        if let Some(flag) = &self.live_stop {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Ok(mut op) = self.operation.lock() {
            op.phase = DownloadPhase::Downloading(if pt {
                "Finalizando gravação...".to_string()
            } else {
                "Finalizing recording...".to_string()
            });
        }
    }

    pub fn clear_temp_files(&self) -> usize {
        let dir = &self.config.default_download_dir;
        let mut count = 0;
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let is_temp = name.ends_with(".part")
                    || name.ends_with(".ytdl")
                    || name.ends_with(".rawaudio")
                    || name.ends_with(".whisper.wav")
                    || name.contains(".transcribe.")
                    || name.starts_with("temp_audio_")
                    || name.starts_with("temp_video_");
                if is_temp && path.is_file() && std::fs::remove_file(&path).is_ok() {
                    count += 1;
                }
            }
        }
        count
    }

    /// Limpa os temporários e avisa o resultado por toast (botão em Início,
    /// Música, Vídeo, Configurações e na paleta de comandos).
    pub fn clear_temp_files_toast(&mut self) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let n = self.clear_temp_files();
        self.toast(
            if pt {
                format!("{} arquivo(s) temporário(s) removido(s)", n)
            } else {
                format!("{} temp file(s) removed", n)
            },
            false,
        );
    }

    pub fn reinstall_dependencies(&mut self) {
        let libs = crate::paths::data_dir().join("libs");
        let _ = std::fs::remove_dir_all(&libs);
        self.engine = None;
        *self.engine_holder.lock().unwrap() = None;
        self.engine_spawned.store(false, Ordering::Relaxed);
    }

    pub fn archive_old(&self, days: i64) -> usize {
        let dest = self.config.default_download_dir.join("Arquivo");
        std::fs::create_dir_all(&dest).ok();
        let cutoff = chrono::Local::now().naive_local()
            - chrono::Duration::days(days);
        let mut moved = 0;
        for entry in self.db.all_active_history() {
            let created = chrono::NaiveDateTime::parse_from_str(
                &entry.created_at,
                "%Y-%m-%d %H:%M:%S",
            );
            let old_enough = created.map(|c| c < cutoff).unwrap_or(false);
            let src = std::path::PathBuf::from(&entry.file_path);
            if old_enough && src.is_file() {
                if let Some(name) = src.file_name() {
                    let target = dest.join(name);
                    if std::fs::rename(&src, &target).is_ok()
                        || (std::fs::copy(&src, &target).is_ok()
                            && std::fs::remove_file(&src).is_ok())
                    {
                        self.db
                            .update_file_path(entry.id, &target.to_string_lossy());
                        self.music.lib.set_path(&entry.file_path, &target.to_string_lossy());
                        moved += 1;
                    }
                }
            }
        }
        moved
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.push_toast(text.into(), error, None);
    }

    pub fn toast_undo(&mut self, text: impl Into<String>, history_id: i64) {
        self.push_toast(text.into(), false, Some(Undo::History(history_id)));
    }

    pub fn toast_with(&mut self, text: impl Into<String>, undo: Undo) {
        self.push_toast(text.into(), false, Some(undo));
    }

    pub fn undo(&mut self, what: Undo) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        match what {
            Undo::History(id) => {
                self.db.restore_history(id);
                self.toast(if pt { "Restaurado" } else { "Restored" }, false);
            }
            Undo::Batch(batch) => crate::ui::batch::undo(self, batch),
            Undo::Order(playlist, ids) => {
                self.music.lib.reorder_playlist(playlist, &ids);
                self.toast(if pt { "Desfeito" } else { "Undone" }, false);
            }
            Undo::Artist { name, kind, before } => {
                self.music.lib.restore_artist_rule(&name, kind, before.as_deref());
                self.toast(if pt { "Desfeito" } else { "Undone" }, false);
            }
        }
    }

    /// Abre um arquivo baixado: música que está na biblioteca toca aqui mesmo; o
    /// resto vai para o programa padrão do sistema.
    pub fn open_media(&mut self, path: &str) {
        let known = self.music.by_path(path).filter(|t| !t.missing).map(|t| t.id);
        if let (Some(id), true) = (known, self.music.can_play()) {
            let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
            let all = self.music.tracks.iter().map(|t| t.id).collect();
            self.music.play(id, all, if pt { "Biblioteca" } else { "Library" });
        } else {
            open::that(path).ok();
        }
    }

    /// Remove um item do histórico. Se `delete_file`, move também o arquivo para a
    /// Lixeira do sistema (recuperável); caso contrário, só o registro (com desfazer).
    pub fn delete_history_item(&mut self, id: i64, path: &str, delete_file: bool) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        self.db.delete_history(id);
        self.selected.remove(&id);
        if !delete_file {
            self.toast_undo(
                if pt { "Movido para a lixeira" } else { "Moved to trash" },
                id,
            );
            return;
        }
        let p = std::path::PathBuf::from(path);
        if !p.exists() {
            self.toast_undo(
                if pt {
                    "Removido do histórico (arquivo não encontrado)"
                } else {
                    "Removed from history (file not found)"
                },
                id,
            );
            return;
        }
        let in_library = self.music.by_path(path).map(|t| t.id);
        if let Some(id) = in_library {
            self.music.lib.set_missing(id, true);
        }
        // Exclusão do arquivo em background: no Windows, mover para a Lixeira é
        // uma chamada COM do Explorer que pode levar segundos — na thread da UI
        // ela congela o app e impede excluir vários itens em sequência.
        // Preferir a Lixeira do SO (recuperável); só apagar de vez se falhar.
        let (trashed, deleted, failed) = if pt {
            (
                "\u{e4a6} Item e arquivo enviados para a Lixeira",
                "\u{e4a6} Item e arquivo excluídos",
                "Removido do histórico, mas não foi possível excluir o arquivo",
            )
        } else {
            (
                "\u{e4a6} Item and file sent to the Recycle Bin",
                "\u{e4a6} Item and file deleted",
                "Removed from history, but the file could not be deleted",
            )
        };
        Self::spawn_trash_delete(self.toast_queue.clone(), p, false, trashed, deleted, failed);
    }

    /// Remove uma pasta rastreada e a apaga de fato do disco (vai para a Lixeira
    /// do sistema, recuperável). Roda em background pelo mesmo motivo do delete
    /// de histórico: mover uma pasta grande para a Lixeira pode levar segundos.
    pub fn delete_folder(&mut self, id: i64, path: String) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        self.db.delete_folder(id);
        let p = std::path::PathBuf::from(&path);
        if !p.exists() {
            self.toast(
                if pt {
                    "Removida da lista (pasta não encontrada no disco)"
                } else {
                    "Removed from the list (folder not found on disk)"
                },
                false,
            );
            return;
        }
        let (trashed, deleted, failed) = if pt {
            (
                "\u{e4a6} Pasta enviada para a Lixeira",
                "\u{e4a6} Pasta excluída",
                "Removida da lista, mas não foi possível excluir a pasta do disco",
            )
        } else {
            (
                "\u{e4a6} Folder sent to the Recycle Bin",
                "\u{e4a6} Folder deleted",
                "Removed from the list, but the folder could not be deleted from disk",
            )
        };
        Self::spawn_trash_delete(self.toast_queue.clone(), p, true, trashed, deleted, failed);
    }

    /// Envia `path` para a Lixeira do SO em background (recuperável); se falhar,
    /// apaga de vez — arquivo ou diretório conforme `is_dir`. Enfileira um toast
    /// com a mensagem correspondente ao resultado. Roda fora da thread de UI
    /// (spawn_blocking) porque no Windows a Lixeira é uma chamada COM que pode
    /// levar segundos e congelaria a interface.
    fn spawn_trash_delete(
        toast_queue: Arc<Mutex<Vec<(String, bool)>>>,
        path: std::path::PathBuf,
        is_dir: bool,
        trashed: &'static str,
        deleted: &'static str,
        failed: &'static str,
    ) {
        tokio::task::spawn_blocking(move || {
            let (msg, err) = if trash::delete(&path).is_ok() {
                (trashed, false)
            } else {
                let removed = if is_dir {
                    std::fs::remove_dir_all(&path).is_ok()
                } else {
                    std::fs::remove_file(&path).is_ok()
                };
                if removed {
                    (deleted, false)
                } else {
                    (failed, true)
                }
            };
            toast_queue.lock().unwrap().push((msg.to_string(), err));
        });
    }

    /// Recarrega o cache de histórico se a época de escrita mudou desde a última
    /// carga — inclui escritas feitas por threads de background (downloads
    /// concluídos), pois a época é um `static` compartilhado pelo processo.
    fn ensure_history_cache(&mut self) {
        let epoch = crate::db::database::history_epoch();
        if epoch != self.history_cache_epoch {
            self.history_cache = self.db.all_active_history();
            self.history_cache_epoch = epoch;
        }
    }

    /// Histórico ativo completo (ordenado por data desc), servido do cache.
    pub fn active_history(&mut self) -> Vec<crate::db::database::HistoryEntry> {
        self.ensure_history_cache();
        self.history_cache.clone()
    }

    /// Histórico ativo de um tipo de mídia, limitado — equivalente a
    /// `db.get_history(media_type, limit)`, mas servido do cache.
    pub fn history_for(
        &mut self,
        media_type: &str,
        limit: usize,
    ) -> Vec<crate::db::database::HistoryEntry> {
        self.ensure_history_cache();
        self.history_cache
            .iter()
            .filter(|h| h.media_type == media_type)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Quantidade de itens ativos de um tipo de mídia — equivalente a
    /// `db.stats(media_type).0`, servido do cache.
    pub fn history_count(&mut self, media_type: &str) -> i64 {
        self.ensure_history_cache();
        self.history_cache
            .iter()
            .filter(|h| h.media_type == media_type)
            .count() as i64
    }

    /// Pastas rastreadas, servidas do cache (recarrega só quando a época muda).
    pub fn folders(&mut self) -> Vec<crate::db::database::FolderEntry> {
        let epoch = crate::db::database::folders_epoch();
        if epoch != self.folders_cache_epoch {
            self.folders_cache = self.db.get_folders();
            self.folders_cache_epoch = epoch;
        }
        self.folders_cache.clone()
    }

    fn push_toast(&mut self, text: String, error: bool, undo: Option<Undo>) {
        self.toasts.push(Toast {
            text,
            error,
            created: std::time::Instant::now(),
            undo,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn request_thumb(&mut self, file_path: &str) {
        if self.thumb_textures.contains_key(file_path)
            || self.thumb_inflight.contains(file_path)
        {
            return;
        }
        let src = std::path::Path::new(file_path);
        if !src.is_file() {
            return;
        }
        let mtime = std::fs::metadata(src)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        file_path.hash(&mut hasher);
        mtime.hash(&mut hasher);
        let jpg = Self::thumb_dir().join(format!("{:x}.jpg", hasher.finish()));

        self.thumb_inflight.insert(file_path.to_string());

        if jpg.exists() {
            self.thumb_ready
                .lock()
                .unwrap()
                .push((file_path.to_string(), jpg));
            return;
        }

        let Some(engine) = self.engine.clone() else {
            return;
        };
        let ready = self.thumb_ready.clone();
        let fp = file_path.to_string();
        tokio::spawn(async move {
            if engine.generate_thumbnail(&fp, &jpg).await.is_ok() {
                ready.lock().unwrap().push((fp, jpg));
            }
        });
    }

    fn queue_path() -> PathBuf {
        crate::paths::data_dir().join("queue.json")
    }

    fn thumb_dir() -> PathBuf {
        crate::paths::data_dir().join("thumbs")
    }

    fn load_ready_thumbs(&mut self, ctx: &egui::Context) {
        let ready: Vec<(String, PathBuf)> = {
            let mut r = self.thumb_ready.lock().unwrap();
            if r.is_empty() {
                return;
            }
            let n = r.len().min(6);
            r.drain(..n).collect()
        };
        let more = !self.thumb_ready.lock().unwrap().is_empty();
        for (fp, jpg) in ready {
            if let Some(tex) = load_texture_from_file(ctx, &jpg) {
                self.thumb_textures.insert(fp.clone(), tex);
            }
            self.thumb_inflight.remove(&fp);
        }
        if more {
            ctx.request_repaint();
        }
    }

    pub fn request_wm_preview(&mut self, sig: String) {
        if self.wm_preview_busy || sig == self.wm_preview_sig {
            return;
        }
        let (Some(video), wm) = (
            self.wm_preview_video.clone(),
            self.config.watermark_path.clone(),
        ) else {
            return;
        };
        if wm.trim().is_empty() {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.wm_preview_sig = sig;
        self.wm_preview_busy = true;
        let out = Self::thumb_dir().join("wm_preview.jpg");
        let pos = self.config.watermark_pos.clone();
        let scale = self.config.watermark_scale;
        let opacity = self.config.watermark_opacity;
        let slot = self.wm_preview_ready.clone();
        tokio::spawn(async move {
            let r = engine
                .watermark_preview(&video.to_string_lossy(), &wm, &out, &pos, scale, opacity)
                .await;
            *slot.lock().unwrap() = r.ok();
        });
    }

    fn load_wm_preview(&mut self, ctx: &egui::Context) {
        let ready = self.wm_preview_ready.lock().unwrap().take();
        if let Some(jpg) = ready {
            self.wm_preview_tex = load_texture_from_file(ctx, &jpg);
            self.wm_preview_busy = false;
            ctx.request_repaint();
        }
    }

    pub fn open_tag_editor(&mut self, path: String) {
        let t = self.current_tags(&path);
        self.tag_editor = Some(TagEditState::new(path, t));
    }

    /// As etiquetas do arquivo; o que faltar nele vem do que a biblioteca já mostra.
    pub fn current_tags(&self, path: &str) -> crate::download::engine::AudioTags {
        let mut t = crate::download::engine::read_audio_tags(path);
        if let Some(known) = self.music.by_path(path) {
            let number = |n: i64| if n > 0 { n.to_string() } else { String::new() };
            for (tag, shown) in [
                (&mut t.title, known.title.clone()),
                (&mut t.artist, known.artist.clone()),
                (&mut t.album, known.album.clone()),
                (&mut t.album_artist, known.album_artist.clone()),
                (&mut t.genre, known.genre.clone()),
                (&mut t.year, number(known.year)),
                (&mut t.track, number(known.track_no)),
                (&mut t.bpm, number(known.bpm)),
            ] {
                if tag.trim().is_empty() {
                    *tag = shown;
                }
            }
        }
        if t.title.trim().is_empty() {
            let stem = std::path::Path::new(path).file_stem().unwrap_or_default();
            t.title = stem.to_string_lossy().into_owned();
        }
        t
    }

    /// Grava no arquivo e na biblioteca. O segundo valor diz se a capa ficou
    /// guardada no app, por o arquivo não a aceitar.
    pub fn write_song(
        &mut self,
        path: &str,
        t: &crate::download::engine::AudioTags,
        cover: &crate::download::engine::CoverEdit,
    ) -> (Result<(), String>, bool) {
        use crate::download::engine::{CoverEdit, write_audio_tags};
        let saved = self.music.with_file_free(path, || write_audio_tags(path, t, cover).map_err(|e| e.to_string()));
        // Arquivo que não aceita capa (WebM e outros): ela fica guardada no app.
        let own = crate::music::covers::own_cover(path);
        let keep = |bytes: &[u8]| {
            own.parent().map(std::fs::create_dir_all);
            crate::paths::write_atomic(&own, bytes).is_ok()
        };
        let kept_here = match (&saved, cover) {
            (Ok(()), CoverEdit::Set(_) | CoverEdit::Remove) => {
                let _ = std::fs::remove_file(&own);
                false
            }
            (Err(_), CoverEdit::Set(jpeg)) => keep(jpeg),
            (Err(_), CoverEdit::Remove) => keep(&[]),
            _ => false,
        };
        // O nome vale na biblioteca mesmo quando o formato não guarda etiquetas.
        self.music.lib.update_tags(path, t.title.trim(), t.artist.trim(), t.album.trim());
        self.music.lib.update_extra(path, &crate::music::scan::extra_of(t));
        if *cover != CoverEdit::Keep {
            self.music.covers.forget(&crate::music::covers::Art::Track(path.to_string()));
        }
        self.music.lib.forget_file_look(path);
        (saved, kept_here)
    }

    pub fn save_tags(&mut self, ed: TagEditState) {
        use crate::download::engine::CoverEdit;
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let (saved, kept_here) = self.write_song(&ed.path, &ed.t, &ed.cover);
        match saved {
            Ok(()) => self.toast(if pt { "\u{e478} Música atualizada" } else { "\u{e478} Song updated" }, false),
            Err(e) if kept_here => {
                crate::applog::info(&format!("capa guardada no app para {}: {e}", ed.path));
                let msg = if pt {
                    "\u{e478} Capa salva no Volumen (este arquivo não aceita capa dentro dele)"
                } else {
                    "\u{e478} Cover saved in Volumen (this file can't hold one)"
                };
                self.toast(msg, false);
            }
            Err(e) => {
                crate::applog::error(&format!("editar {}: {e}", ed.path));
                let known = self.music.by_path(&ed.path).is_some();
                let what = match (pt, known, matches!(ed.cover, CoverEdit::Keep)) {
                    (true, true, true) => "Mudou só no Volumen: não consegui gravar no arquivo",
                    (false, true, true) => "Changed in Volumen only: couldn't write to the file",
                    (true, _, _) => "Não consegui gravar no arquivo, e a capa ficou como estava",
                    (false, _, _) => "Couldn't write to the file, so the cover stayed as it was",
                };
                self.toast(format!("{what} ({e})"), true);
            }
        }
    }

    pub fn detect_bpm(&mut self, ed: &mut TagEditState) {
        let Some(eng) = self.engine.clone() else {
            return;
        };
        let path = ed.path.clone();
        ed.detecting = true;
        let slot = self.bpm_result.clone();
        tokio::spawn(async move {
            let r = eng.detect_bpm(&path).await.unwrap_or(0);
            *slot.lock().unwrap() = Some(r);
        });
    }

    fn load_bpm_result(&mut self) {
        let r = self.bpm_result.lock().unwrap().take();
        if let Some(bpm) = r {
            if let Some(ed) = self.tag_editor.as_mut() {
                ed.detecting = false;
                if bpm > 0 {
                    ed.t.bpm = bpm.to_string();
                }
            }
            if bpm == 0 {
                self.toast("Não foi possível detectar o BPM.", true);
            }
        }
    }

    pub fn export_playlist(&mut self, entries: Vec<(String, String)>) {
        if entries.is_empty() {
            self.toast("Nada para exportar.", true);
            return;
        }
        let Some(mut out) = rfd::FileDialog::new()
            .add_filter("Playlist", &["m3u8", "m3u"])
            .set_file_name("playlist.m3u8")
            .save_file()
        else {
            return;
        };
        if out.extension().is_none() {
            out.set_extension("m3u8");
        }
        let mut s = String::from("#EXTM3U\n");
        for (title, path) in &entries {
            s.push_str(&format!("#EXTINF:-1,{}\n{}\n", title, path));
        }
        match std::fs::write(&out, s) {
            Ok(_) => self.toast("Playlist exportada.", false),
            Err(e) => self.toast(&format!("Falha ao exportar: {}", e), true),
        }
    }

    pub fn refresh_deps(&self) {
        let Some(eng) = self.engine.clone() else {
            return;
        };
        let slot = self.deps_status.clone();
        tokio::spawn(async move {
            let rows = eng.dependency_status().await;
            *slot.lock().unwrap() = rows;
        });
    }

    pub fn show_metadata(&mut self, file: String) {
        let title = std::path::Path::new(&file)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Arquivo".to_string());
        *self.info_window.lock().unwrap() = Some((title.clone(), "...".to_string()));
        let engine = self.engine.clone();
        let win = self.info_window.clone();
        tokio::spawn(async move {
            let Some(eng) = engine else { return };
            let body = match eng.probe_metadata(&file).await {
                Ok(t) => t,
                Err(e) => format!("Erro: {}", e),
            };
            *win.lock().unwrap() = Some((title, body));
        });
    }

    pub fn export_zip(&mut self, files: Vec<std::path::PathBuf>) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let files: Vec<std::path::PathBuf> = files.into_iter().filter(|p| p.is_file()).collect();
        if files.is_empty() {
            self.toast(if pt { "Nada para exportar." } else { "Nothing to export." }, true);
            return;
        }
        let Some(dest) = rfd::FileDialog::new()
            .add_filter("Zip", &["zip"])
            .set_file_name("lumen_export.zip")
            .save_file()
        else {
            return;
        };
        let q = self.toast_queue.clone();
        self.toast(if pt { "Exportando .zip..." } else { "Exporting .zip..." }, false);
        tokio::task::spawn_blocking(move || {
            use std::io::Write;
            let res = (|| -> std::io::Result<usize> {
                let f = std::fs::File::create(&dest)?;
                let mut zip = zip::ZipWriter::new(f);
                let opts = zip::write::SimpleFileOptions::default();
                let mut n = 0usize;
                for p in &files {
                    let bytes = match std::fs::read(p) {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    let name = p
                        .file_name()
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_else(|| format!("arquivo_{}", n));
                    zip.start_file(name, opts)
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
                    zip.write_all(&bytes)?;
                    n += 1;
                }
                zip.finish()
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
                Ok(n)
            })();
            let (msg, err) = match res {
                Ok(n) => (
                    if pt {
                        format!("\u{e184} {} arquivo(s) exportado(s)", n)
                    } else {
                        format!("\u{e184} {} file(s) exported", n)
                    },
                    false,
                ),
                Err(e) => (format!("\u{e4f8} {}", e), true),
            };
            q.lock().unwrap().push((msg, err));
        });
    }

    pub fn verify_file(&mut self, path: String) {
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let engine = self.engine.clone();
        let q = self.toast_queue.clone();
        self.toast(if pt { "Verificando integridade..." } else { "Verifying integrity..." }, false);
        tokio::spawn(async move {
            let Some(eng) = engine else { return };
            let (msg, err) = match eng.verify_integrity(&path).await {
                Ok(()) => (
                    (if pt { "\u{e184} Arquivo íntegro" } else { "\u{e184} File OK" }).to_string(),
                    false,
                ),
                Err(e) => (
                    format!("{} {}", if pt { "\u{e4f8} Problema:" } else { "\u{e4f8} Issue:" }, e),
                    true,
                ),
            };
            q.lock().unwrap().push((msg, err));
        });
    }

    fn update_toasts(&mut self) {
        let queued: Vec<(String, bool)> = {
            let mut q = self.toast_queue.lock().unwrap();
            std::mem::take(&mut *q)
        };
        for (text, err) in queued {
            self.toast(text, err);
        }

        self.toasts
            .retain(|t| t.created.elapsed().as_secs_f32() < 4.0);

        let phase = { self.operation.lock().unwrap().phase.clone() };
        match phase {
            DownloadPhase::Completed(ref p) => {
                let key = format!("ok:{}", p);
                if self.last_signaled.as_deref() != Some(key.as_str()) {
                    self.last_signaled = Some(key);
                    self.music.forget_lyrics();
                    let name = std::path::Path::new(p)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.toast(format!("\u{e184} Concluído: {}", name), false);
                }
            }
            DownloadPhase::Failed(ref e) => {
                let key = format!("err:{}", e);
                if self.last_signaled.as_deref() != Some(key.as_str()) {
                    self.last_signaled = Some(key);
                    self.toast(format!("\u{e4f8} Falhou: {}", e), true);
                }
            }
            _ => self.last_signaled = None,
        }
    }

    pub fn cancel_operation(&mut self) {
        // Mata a árvore de processos (yt-dlp + ffmpeg) antes de abortar a task,
        // senão o ffmpeg fica órfão e trava o fechamento do app.
        if let Some(eng) = &self.engine {
            eng.kill_downloads();
        }
        if let Some(handle) = self.download_task.take() {
            handle.abort();
        }
        let (folder, file_name) = {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Idle;
            (op.folder_path.clone(), op.file_name.clone())
        };
        if let Some(stem) = std::path::Path::new(&file_name).file_stem().and_then(|s| s.to_str()) {
            crate::download::engine::cleanup_partials(&folder, stem);
        }
        self.live_stop = None;
        self.live_started = None;
    }

    pub fn start_url_download(&mut self, url: String, media_type: MediaType) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let s = crate::ui::i18n::s(self.config.lang);
        if !crate::download::engine::looks_like_url(&url) {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Failed(if self.config.lang == crate::ui::i18n::Lang::Pt {
                "URL inválida. Cole um link válido (ex.: https://...)".to_string()
            } else {
                "Invalid URL. Paste a valid link (e.g. https://...)".to_string()
            });
            return;
        }

        let format = match media_type {
            MediaType::Music => self.config.music_format.clone(),
            MediaType::Video => self.config.video_format.clone(),
            MediaType::Convert => return,
        };

        self.last_download = Some((url.clone(), media_type));

        {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Fetching;
            op.url = url.clone();
            op.media_type = media_type;
            op.output_format = format;
            op.quality = self.config.quality.clone();
            op.folder_path = self.config.default_download_dir.clone();
            op.create_subfolder = false;
            op.progress = None;
            op.preview = None;
        }

        let op_ref = self.operation.clone();
        let engine = self.engine.clone();
        let template = self.config.filename_template.clone();
        let smart = self.config.smart_rename;
        let err_engine = s.err_engine.to_string();
        self.download_task = Some(tokio::spawn(async move {
            match engine {
                Some(ref eng) => {
                    let url = eng.resolve_source(&url).await;
                    op_ref.lock().unwrap().url = url.clone();
                    match eng.fetch_preview(&url).await {
                    Ok(preview) => {
                        let mut op = op_ref.lock().unwrap();
                        op.title = preview.title.clone();
                        // Link direto de imagem: guarda como é, venha da aba que vier.
                        if let Some(ext) = preview.image {
                            op.media_type = MediaType::Video;
                            op.output_format = ext.to_string();
                        }
                        let clean_title = if smart {
                            crate::download::engine::smart_clean_name(&preview.title)
                        } else {
                            preview.title.clone()
                        };
                        let base = crate::download::engine::apply_template(
                            &template,
                            &clean_title,
                            &preview.channel,
                        );
                        let safe = crate::download::engine::sanitize_filename(&base);
                        op.file_name = format!("{}.{}", safe, op.output_format);
                        op.is_live = preview.is_live;
                        op.preview = Some(preview);
                        op.phase = DownloadPhase::Configuring;
                    }
                    Err(e) => {
                        let mut op = op_ref.lock().unwrap();
                        op.phase = DownloadPhase::Failed(
                            crate::download::engine::friendly_error(&e.to_string()),
                        );
                    }
                    }
                }
                None => {
                    let mut op = op_ref.lock().unwrap();
                    op.phase = DownloadPhase::Failed(err_engine);
                }
            }
        }));
    }

    pub fn find_orphans(&mut self) {
        const MAX_DEPTH: usize = 3;
        let trashed: Vec<_> = ["music", "video", "convert"]
            .iter()
            .flat_map(|m| self.db.get_deleted_history(m, 9999))
            .collect();
        let known: std::collections::HashSet<String> = self
            .db
            .all_active_history()
            .iter()
            .chain(&trashed)
            .map(|e| e.file_path.to_lowercase())
            // O que está na biblioteca também não é órfão.
            .chain(self.music.tracks.iter().map(|t| t.path.to_lowercase()))
            .collect();
        let exts = [
            "mp4", "mkv", "webm", "avi", "mov", "mp3", "m4a", "flac", "opus", "ogg", "wav",
            "aac", "aiff", "jpg", "jpeg", "png", "webp", "avif", "gif", "pdf", "txt",
        ];
        let mut found = Vec::new();
        let dir = self.config.default_download_dir.clone();
        let mut stack = vec![(dir, 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if depth < MAX_DEPTH {
                        stack.push((p, depth + 1));
                    }
                } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if exts.contains(&ext.to_lowercase().as_str())
                        && !known.contains(&p.to_string_lossy().to_lowercase())
                    {
                        found.push(p);
                    }
                }
            }
        }
        found.sort();
        found.truncate(500);
        self.orphans = Some(found);
    }

    pub fn repeat_last_download(&mut self) {
        if let Some((url, mt)) = self.last_download.clone() {
            self.start_url_download(url, mt);
        } else {
            self.toast(if self.config.lang == crate::ui::i18n::Lang::Pt {
                "Nenhum download recente para repetir."
            } else {
                "No recent download to repeat."
            }, true);
        }
    }

    pub fn start_inspect(&mut self, url: String) {
        let url = url.trim().to_string();
        {
            let mut i = self.inspector.lock().unwrap();
            i.open = true;
            i.url = url.clone();
            i.rows.clear();
            i.error = None;
            if !crate::download::engine::looks_like_url(&url) {
                i.loading = false;
                i.error = Some("URL inválida.".to_string());
                return;
            }
            i.loading = true;
        }
        let engine = self.engine.clone();
        let insp = self.inspector.clone();
        let err_engine = crate::ui::i18n::s(self.config.lang).err_engine.to_string();
        tokio::spawn(async move {
            let Some(eng) = engine else {
                let mut i = insp.lock().unwrap();
                i.loading = false;
                i.error = Some(err_engine);
                return;
            };
            match eng.list_formats(&url).await {
                Ok(rows) => {
                    let mut i = insp.lock().unwrap();
                    i.rows = rows;
                    i.loading = false;
                }
                Err(e) => {
                    let mut i = insp.lock().unwrap();
                    i.error = Some(crate::download::engine::friendly_error(&e.to_string()));
                    i.loading = false;
                }
            }
        });
    }

    pub fn start_url_thumbnail(&mut self, url: String) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        if !crate::download::engine::looks_like_url(&url) {
            self.operation.lock().unwrap().phase =
                DownloadPhase::Failed("URL inválida.".to_string());
            return;
        }
        let s = crate::ui::i18n::s(self.config.lang);
        {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Downloading(if self.config.lang == crate::ui::i18n::Lang::Pt {
                "Baixando miniatura...".to_string()
            } else {
                "Downloading thumbnail...".to_string()
            });
            op.progress = None;
            op.preview = None;
        }
        let op_ref = self.operation.clone();
        let engine = self.engine.clone();
        let folder = self.config.default_download_dir.clone();
        let err_engine = s.err_engine.to_string();
        self.download_task = Some(tokio::spawn(async move {
            let Some(eng) = engine else {
                op_ref.lock().unwrap().phase =
                    DownloadPhase::Failed(err_engine);
                return;
            };
            match eng.download_thumbnail_file(&url, &folder).await {
                Ok(p) => {
                    op_ref.lock().unwrap().phase =
                        DownloadPhase::Completed(p.to_string_lossy().to_string());
                }
                Err(e) => {
                    op_ref.lock().unwrap().phase = DownloadPhase::Failed(
                        crate::download::engine::friendly_error(&e.to_string()),
                    );
                }
            }
        }));
    }

    pub fn start_url_transcribe(&mut self, url: String, media_type: MediaType) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        if !crate::download::engine::looks_like_url(&url) {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Failed(
                "URL inválida. Cole um link válido (ex.: https://...)".to_string(),
            );
            return;
        }

        {
            let mut op = self.operation.lock().unwrap();
            op.phase = DownloadPhase::Downloading("Transcrevendo: baixando áudio...".to_string());
            op.url = url.clone();
            op.media_type = media_type;
            op.progress = None;
            op.preview = None;
        }

        let op_ref = self.operation.clone();
        let engine = self.engine.clone();
        let folder = self.config.default_download_dir.clone();
        let db_path = self.config.db_path();
        let lang = self
            .config
            .sub_langs
            .split(',')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let notify = self.config.notify_on_complete;
        let translate = self.config.transcribe_translate;
        let mt_str = if media_type == MediaType::Music {
            "music"
        } else {
            "video"
        };

        let err_engine = crate::ui::i18n::s(self.config.lang).err_engine.to_string();
        self.download_task = Some(tokio::spawn(async move {
            let eng = match engine {
                Some(e) => e,
                None => {
                    op_ref.lock().unwrap().phase =
                        DownloadPhase::Failed(err_engine);
                    return;
                }
            };
            std::fs::create_dir_all(&folder).ok();

            let title = eng
                .fetch_info(&url)
                .await
                .unwrap_or_else(|_| "transcricao".to_string());
            op_ref.lock().unwrap().title = title.clone();

            let safe = crate::download::engine::sanitize_filename(&title);
            let tmp = folder.join(format!("{}.transcribe.m4a", safe));
            let opts = crate::download::engine::DownloadOptions {
                is_audio: true,
                format: "m4a".to_string(),
                ..Default::default()
            };
            let audio = match eng
                .fetch_and_download(&url, &tmp.to_string_lossy(), opts, |_| {})
                .await
            {
                Ok(p) => p,
                Err(e) => {
                    op_ref.lock().unwrap().phase = DownloadPhase::Failed(
                        crate::download::engine::friendly_error(&e.to_string()),
                    );
                    return;
                }
            };

            op_ref.lock().unwrap().phase =
                DownloadPhase::Downloading("Transcrevendo com o Whisper...".to_string());

            let result = eng
                .transcribe(&audio.to_string_lossy(), &lang, translate)
                .await;
            let _ = std::fs::remove_file(&audio);

            match result {
                Ok(txt) => {
                    let db = crate::db::database::Database::open(&db_path);
                    let size = std::fs::metadata(&txt).ok().map(|m| m.len() as i64);
                    db.add_history(
                        &url,
                        &title,
                        mt_str,
                        "txt",
                        "",
                        &folder.to_string_lossy(),
                        &txt.to_string_lossy(),
                        size,
                    );
                    op_ref.lock().unwrap().phase =
                        DownloadPhase::Completed(txt.to_string_lossy().to_string());
                    if notify {
                        crate::notify::send("Transcrição concluída", &title);
                    }
                }
                Err(e) => {
                    op_ref.lock().unwrap().phase = DownloadPhase::Failed(
                        crate::download::engine::friendly_error(&e.to_string()),
                    );
                }
            }
        }));
    }

    pub fn ensure_engine(&mut self) {
        if self.engine.is_some() {
            return;
        }

        if !self.engine_spawned.load(Ordering::Relaxed) {
            self.engine_spawned.store(true, Ordering::Relaxed);
            let output_dir = self.config.default_download_dir.clone();
            let holder = self.engine_holder.clone();
            let error_slot = self.engine_error.clone();
            *error_slot.lock().unwrap() = None;

            tokio::spawn(async move {
                match DownloadEngine::new(output_dir).await {
                    Ok(eng) => {
                        let mut e = holder.lock().unwrap();
                        *e = Some(eng);
                    }
                    Err(e) => {
                        crate::applog::error(&format!("falha ao iniciar o motor: {e}"));
                        *error_slot.lock().unwrap() = Some(e.to_string());
                    }
                }
            });
        }

        if let Some(engine) = self.engine_holder.lock().unwrap().take() {
            self.engine = Some(Arc::new(engine));
        }
    }

    pub fn system_is_dark(&self) -> bool {
        self.system_dark
    }

    /// Cenário do tema em uso, se ele tiver um.
    pub fn skin(&self) -> Option<crate::ui::skins::Skin> {
        crate::ui::skins::Skin::of(self.config.active_palette(self.system_is_dark()))
    }

    /// Cores que valem agora: tema escolhido, destaque do usuário e, se ligado, a
    /// cor da capa do que está tocando.
    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        crate::ui::theme::set_compact(self.config.compact_ui);
        let cover = self.cover_accent;
        let dark = self.system_dark;
        crate::ui::theme::activate(ctx, self.config.colors(dark, cover));
        crate::ui::theme::use_display_font(ctx, self.skin());
    }

    /// Nova tentativa de iniciar o motor, a partir da tela de erro.
    fn retry_engine(&mut self) {
        *self.engine_error.lock().unwrap() = None;
        self.engine_spawned.store(false, Ordering::Relaxed);
    }

    fn render_loading(&mut self, root: &mut egui::Ui) {
        use crate::ui::theme;
        let s = crate::ui::i18n::s(self.config.lang);
        let pt = self.config.lang == crate::ui::i18n::Lang::Pt;
        let error = self.engine_error.lock().unwrap().clone();
        let mut retry = false;
        let mut open_log = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::bg_app()))
            .show(root, |ui: &mut egui::Ui| {
                crate::ui::titlebar::strip(ui, None);
                crate::ui::titlebar::chrome(ui.ctx(), pt);
                ui.add_space(ui.available_height() * 0.38);
                ui.vertical_centered(|ui: &mut egui::Ui| {
                    ui.label(
                        egui::RichText::new("◆ Lumen")
                            .size(34.0)
                            .family(crate::ui::theme::bold())
                            .color(theme::accent()),
                    );
                    ui.add_space(6.0);
                    if let Some(err) = &error {
                        ui.label(
                            egui::RichText::new(if pt {
                                "Não foi possível preparar o motor de download"
                            } else {
                                "Couldn't set up the download engine"
                            })
                            .size(15.0)
                            .color(theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(if pt {
                                "Na primeira execução o app baixa o yt-dlp e o ffmpeg. Confira a conexão com a internet e tente de novo."
                            } else {
                                "On first run the app downloads yt-dlp and ffmpeg. Check your internet connection and try again."
                            })
                            .size(13.0)
                            .color(theme::text_muted()),
                        );
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(err).size(12.0).color(theme::text_muted()));
                        ui.add_space(14.0);
                        if ui
                            .add(theme::accent_button(if pt { "Tentar de novo" } else { "Try again" }))
                            .clicked()
                        {
                            retry = true;
                        }
                        if ui
                            .add(theme::ghost_button(if pt { "Abrir log" } else { "Open log" }))
                            .clicked()
                        {
                            open_log = true;
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(s.loading_engine)
                                .size(15.0)
                                .color(theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(s.loading_engine_sub)
                                .size(13.0)
                                .color(theme::text_muted()),
                        );
                        ui.add_space(16.0);
                        ui.add(egui::Spinner::new().color(theme::accent()).size(28.0));
                    }
                });
            });
        if retry {
            self.retry_engine();
        }
        if open_log {
            let _ = open::that(crate::paths::data_dir().join("lumen.log"));
        }
    }

    pub fn update(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        if crate::ui::theme::is_compact() != self.config.compact_ui {
            self.restyle = true;
        }
        let system_dark = ctx.system_theme() != Some(egui::Theme::Light);
        if system_dark != self.system_dark {
            self.system_dark = system_dark;
            self.restyle = true;
        }

        if self.live_started.is_some() {
            let downloading = self
                .operation
                .lock()
                .map(|o| matches!(o.phase, DownloadPhase::Downloading(_)))
                .unwrap_or(false);
            if !downloading {
                self.live_stop = None;
                self.live_started = None;
            }
        }

        if !self.style_set {
            crate::ui::theme::install_fonts(ctx);
            self.style_set = true;
            self.restyle = true;
        }

        if self.restyle {
            self.restyle = false;
            self.apply_theme(ctx);
        }

        self.adjust_to_monitor(ctx);
        ctx.set_pixels_per_point(self.config.ui_scale.clamp(0.7, 2.0));

        if self.engine.is_none() {
            self.ensure_engine();
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            self.render_loading(root);
            return;
        }

        self.handle_shortcuts(ctx);
        self.handle_dropped_files(ctx);
        self.persist_window_size(ctx);
        self.check_clipboard();

        if !self.update_checked {
            self.update_checked = true;
            self.auto_update_ytdlp();
            self.ensure_js_runtime();
            self.auto_check_app_update();
        }

        if self.active_tab.id() != self.config.last_tab {
            self.config.last_tab = self.active_tab.id().to_string();
            self.config.save();
        }

        self.load_ready_thumbs(ctx);
        self.load_wm_preview(ctx);
        self.load_bpm_result();
        self.update_toasts();
        let updating_app = matches!(
            *self.app_update.lock().unwrap(),
            crate::updater::UpdateState::Checking | crate::updater::UpdateState::Downloading { .. }
        );
        if self.queue.has_active()
            || updating_app
            || *self.update_status.lock().unwrap() == UpdateStatus::Running
            || !self.toasts.is_empty()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        dashboard::render(self, root);
    }

    fn pump_queue(&mut self) {
        if let Some(engine) = self.engine.clone() {
            let db_path = self.config.db_path();
            let subs = if self.config.subtitles {
                Some(self.config.sub_langs.clone())
            } else {
                None
            };
            let rate = if self.config.rate_limit.trim().is_empty() {
                None
            } else {
                Some(self.config.rate_limit.clone())
            };
            let cloud = if self.config.copy_to_cloud
                && !self.config.cloud_folder.trim().is_empty()
            {
                Some(self.config.cloud_folder.clone())
            } else {
                None
            };
            self.queue.pump(
                engine,
                db_path,
                subs,
                self.config.notify_on_complete,
                crate::ui::i18n::s(self.config.lang).notify_dl_done.to_string(),
                rate,
                self.config.concurrent_fragments,
                self.config.organize_by.clone(),
                cloud,
                self.config.auto_retry,
            );
        }
        let sig = self.queue.signature();
        if sig != self.queue_sig {
            self.queue_sig = sig;
            self.queue.save(&Self::queue_path());
        }
    }

    /// Verificação automática de nova versão do app: no máximo 1×/dia.
    fn auto_check_app_update(&mut self) {
        const DAY: i64 = 24 * 60 * 60;
        let now = chrono::Utc::now().timestamp();
        if !self.config.auto_check_updates || now - self.config.last_app_update_check < DAY {
            return;
        }
        self.config.last_app_update_check = now;
        self.config.save();
        self.check_app_update();
    }

    /// Consulta o GitHub Releases em background (manual ou automático).
    pub fn check_app_update(&mut self) {
        use crate::updater::{self, UpdateState};
        {
            let mut st = self.app_update.lock().unwrap();
            if matches!(*st, UpdateState::Checking | UpdateState::Downloading { .. }) {
                return;
            }
            *st = UpdateState::Checking;
        }
        self.update_banner_closed = false;
        let slot = self.app_update.clone();
        tokio::spawn(async move {
            let next = match updater::fetch_latest().await {
                Ok(info) if updater::is_newer(&info.version, updater::CURRENT_VERSION) => {
                    crate::applog::info(&format!("nova versão disponível: {}", info.version));
                    UpdateState::Available(info)
                }
                Ok(_) => UpdateState::UpToDate,
                Err(e) => {
                    crate::applog::error(&format!("verificação de atualização falhou: {e}"));
                    UpdateState::Error(e)
                }
            };
            *slot.lock().unwrap() = next;
        });
    }

    /// Baixa e verifica (SHA-256) a versão disponível.
    pub fn download_app_update(&mut self) {
        use crate::updater::{self, UpdateState};
        let info = match &*self.app_update.lock().unwrap() {
            UpdateState::Available(info) => info.clone(),
            _ => return,
        };
        let kind = updater::install_kind();
        let Some(asset) = updater::asset_for(&info, kind).cloned() else {
            *self.app_update.lock().unwrap() = UpdateState::Error(
                "o release não tem um pacote para este tipo de instalação".to_string(),
            );
            return;
        };
        let version = info.version.clone();
        *self.app_update.lock().unwrap() = UpdateState::Downloading {
            version: version.clone(),
            progress: 0.0,
        };
        let slot = self.app_update.clone();
        tokio::spawn(async move {
            let progress_slot = slot.clone();
            let v = version.clone();
            let result = updater::download_verified(&info, &asset, move |p| {
                *progress_slot.lock().unwrap() = UpdateState::Downloading {
                    version: v.clone(),
                    progress: p,
                };
            })
            .await;
            *slot.lock().unwrap() = match result {
                Ok(file) => UpdateState::Ready { version, file },
                Err(e) => {
                    crate::applog::error(&format!("download da atualização falhou: {e}"));
                    UpdateState::Error(e)
                }
            };
        });
    }

    /// Há download/gravação em andamento que a atualização interromperia?
    pub fn busy_for_update(&self) -> bool {
        let op_busy = self
            .operation
            .lock()
            .map(|o| matches!(o.phase, DownloadPhase::Fetching | DownloadPhase::Downloading(_)))
            .unwrap_or(false);
        op_busy || self.queue.has_active()
    }

    /// Inicia o instalador / troca o exe e fecha o app.
    pub fn apply_app_update(&mut self, ctx: &egui::Context) {
        use crate::updater::UpdateState;
        let file = match &*self.app_update.lock().unwrap() {
            UpdateState::Ready { file, .. } => file.clone(),
            _ => return,
        };
        match crate::updater::apply(&file) {
            Ok(()) => {
                crate::applog::info("atualização iniciada; fechando o app");
                self.config.save();
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                crate::applog::error(&format!("falha ao aplicar atualização: {e}"));
                *self.app_update.lock().unwrap() = UpdateState::Error(e);
            }
        }
    }

    /// Baixa o runtime JS (Deno) do yt-dlp em background, se ainda não existir.
    /// Sem ele o YouTube perde formatos e dá mais 403 (yt-dlp >= 2025.11.12).
    fn ensure_js_runtime(&self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        tokio::spawn(async move {
            if let Err(e) = engine.ensure_js_runtime().await {
                crate::applog::error(&format!("runtime JS (Deno) indisponível: {e}"));
            }
        });
    }

    fn auto_update_ytdlp(&mut self) {
        // Diário: o YouTube quebra o yt-dlp com frequência, e com o app parado
        // por semanas o binário fica para trás rápido.
        const DAY: i64 = 24 * 60 * 60;
        let now = chrono::Utc::now().timestamp();
        if now - self.config.last_ytdlp_update < DAY {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.config.last_ytdlp_update = now;
        self.config.save();

        let status = self.update_status.clone();
        *status.lock().unwrap() = UpdateStatus::Running;
        tokio::spawn(async move {
            let result = engine.update_ytdlp().await;
            let mut s = status.lock().unwrap();
            *s = match result {
                Ok(_) => UpdateStatus::Done("ok".to_string()),
                Err(e) => UpdateStatus::Error(e.to_string()),
            };
        });
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        // Áudio ou pasta solto numa tela de música entra na biblioteca; no resto do
        // app, e para os outros tipos, abre o conversor como sempre.
        let musical = |p: &PathBuf| p.is_dir() || crate::music::scan::is_audio(p);
        if crate::ui::player_ui::accepts_drop(self.active_tab) && dropped.iter().all(musical) {
            let files = dropped
                .iter()
                .flat_map(|p| if p.is_dir() { crate::music::scan::find_audio(p) } else { vec![p.clone()] })
                .collect();
            let playlist = self.lib.open_playlist.filter(|_| self.active_tab == Tab::Playlists);
            self.music.add_files(files, playlist, ctx);
            return;
        }
        if let Some(path) = dropped.into_iter().next() {
            self.active_tab = Tab::Converter;
            crate::ui::converter_tab::configure_for_file(self, path);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let mut new_tab: Option<Tab> = None;
        let mut escape = false;

        let toggle_palette =
            ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K));
        if toggle_palette {
            self.cmd_palette_open = !self.cmd_palette_open;
            self.cmd_query.clear();
            self.cmd_at = 0;
        }
        if self.cmd_palette_open {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.cmd_palette_open = false;
            }
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.set_fullscreen(ctx, !self.fullscreen);
        }

        crate::ui::player_ui::shortcuts(self, ctx);
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::M)) {
            crate::ui::mini::toggle(self);
        }

        let (cycle_next, cycle_prev) = ctx.input(|i| {
            let t = i.modifiers.command && i.key_pressed(egui::Key::Tab);
            (t && !i.modifiers.shift, t && i.modifiers.shift)
        });
        if cycle_next || cycle_prev {
            let cur = TAB_ORDER
                .iter()
                .position(|t| *t == self.active_tab)
                .unwrap_or(0);
            let n = TAB_ORDER.len();
            let step = if cycle_next { 1 } else { n - 1 };
            let mut next = (cur + step) % n;
            while !TAB_ORDER[next].visible() && next != cur {
                next = (next + step) % n;
            }
            self.go(TAB_ORDER[next]);
        }

        ctx.input(|i| {
            escape = i.key_pressed(egui::Key::Escape);
            if i.modifiers.command {
                if i.key_pressed(egui::Key::Num1) {
                    new_tab = Some(Tab::Home);
                } else if i.key_pressed(egui::Key::Num2) {
                    new_tab = Some(Tab::Music);
                } else if i.key_pressed(egui::Key::Num3) {
                    new_tab = Some(Tab::Video);
                } else if i.key_pressed(egui::Key::Num4) {
                    new_tab = Some(Tab::Converter);
                } else if i.key_pressed(egui::Key::Num5) {
                    new_tab = Some(Tab::Queue);
                } else if i.key_pressed(egui::Key::Num6) {
                    new_tab = Some(Tab::Folders);
                } else if i.key_pressed(egui::Key::Num7) {
                    new_tab = Some(Tab::Settings);
                }
            }
        });

        if let Some(tab) = new_tab {
            self.go(tab);
        }

        // Quem está por cima (editor, diálogo, menu) fecha sozinho com o Esc.
        let covered = ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx);
        if escape && crate::ui::clip_finder::close(self) {
            // Fechou só a janela do clipe.
        } else if escape && covered {
        } else if escape && self.player_ui.fullscreen {
            self.player_ui.fullscreen = false;
        } else if escape && !self.lib.selected.is_empty() {
            self.lib.selected.clear();
        } else if escape {
            let phase = self.operation.lock().unwrap().phase.clone();
            match phase {
                DownloadPhase::Fetching | DownloadPhase::Downloading(_) => self.cancel_operation(),
                DownloadPhase::Idle => {}
                _ => {
                    self.operation.lock().unwrap().phase = DownloadPhase::Idle;
                }
            }
        }
    }

    fn check_clipboard(&mut self) {
        if self.clip_last_check.elapsed().as_millis() < 1200 {
            return;
        }
        self.clip_last_check = std::time::Instant::now();
        if let Some(text) = crate::ui::theme::paste_clipboard() {
            let t = text.trim().to_string();
            if t != self.clip_seen {
                self.clip_seen = t.clone();
                if crate::download::engine::is_valid_url(&t)
                    && t != self.music_url
                    && t != self.video_url
                {
                    self.clip_suggest = Some(t);
                }
            }
        }
    }

    fn persist_window_size(&mut self, ctx: &egui::Context) {
        if self.fullscreen || std::time::Instant::now() < self.window_settle {
            return;
        }
        let (size, maximized) = ctx.input(|i| {
            (i.viewport().inner_rect.map(|r| r.size()), i.viewport().maximized.unwrap_or(false))
        });
        if maximized != self.config.maximized && !self.fullscreen {
            self.config.maximized = maximized;
            self.config_dirty = true;
        }
        if let Some(sz) = size.filter(|_| !maximized && !self.fullscreen) {
            if let Some((tw, th, until)) = self.pending_window_size {
                if ((sz.x - tw).abs() <= 2.0 && (sz.y - th).abs() <= 2.0)
                    || std::time::Instant::now() >= until
                {
                    self.pending_window_size = None;
                } else {
                    return;
                }
            }
            if sz.x > 100.0 && sz.y > 100.0 {
                if (sz.x - self.config.win_w).abs() > 1.0
                    || (sz.y - self.config.win_h).abs() > 1.0
                {
                    self.config.win_w = sz.x;
                    self.config.win_h = sz.y;
                    self.config_dirty = true;
                }
            }
        }
        if self.config_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.config.save();
            self.config_dirty = false;
        }
    }

    /// Recalcula tamanho da janela e `ui_scale` no primeiro frame e sempre
    /// que o monitor mudar (troca para TV, etc.).
    fn adjust_to_monitor(&mut self, ctx: &egui::Context) {
        if self.fullscreen || self.config.maximized {
            return;
        }
        let Some(mon) = ctx.input(|i| i.viewport().monitor_size) else {
            return;
        };
        if mon.x <= 1.0 || mon.y <= 1.0 {
            return;
        }
        let changed = match self.last_monitor_size {
            None => true,
            Some((x, y)) => (x - mon.x).abs() > 1.0 || (y - mon.y).abs() > 1.0,
        };
        if !changed {
            return;
        }
        self.last_monitor_size = Some((mon.x, mon.y));

        let mut dirty = false;
        let (new_w, new_h) = crate::config::settings::fit_window_to_monitor(
            self.config.win_w,
            self.config.win_h,
            mon.x,
            mon.y,
        );
        if (new_w - self.config.win_w).abs() > 1.0 || (new_h - self.config.win_h).abs() > 1.0 {
            self.config.win_w = new_w;
            self.config.win_h = new_h;
            self.pending_window_size =
                Some((new_w, new_h, std::time::Instant::now() + std::time::Duration::from_secs(2)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(new_w, new_h)));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                ((mon.x - new_w) / 2.0).max(0.0),
                ((mon.y - new_h) / 2.0).max(0.0),
            )));
            dirty = true;
        }

        if self.config.auto_ui_scale {
            let scale = crate::config::settings::auto_scale_for_monitor(mon.y);
            if (scale - self.config.ui_scale).abs() > 0.01 {
                self.config.ui_scale = scale;
                dirty = true;
            }
        }

        if dirty {
            self.config.save();
        }
    }
}

impl eframe::App for App {
    /// Continua sendo chamado com a janela minimizada; `ui`, não.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.background(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.music.save();
        if self.config_dirty {
            self.config.save();
        }
        // Encerra downloads/gravações em andamento (mata yt-dlp + ffmpeg filhos),
        // senão processos órfãos seguram os pipes e travam o encerramento do app.
        if let Some(eng) = &self.engine {
            eng.kill_downloads();
        }
        if let Some(eng) = &self.engine {
            eng.kill_clips();
        }
        // Download comum interrompido pelo fechamento: remove os .part órfãos.
        // Gravação de live fica no disco — os .part são a única cópia dos dados
        // e permitem recuperação manual.
        let (downloading, is_live, folder, file_name) = {
            let op = self.operation.lock().unwrap();
            (
                matches!(op.phase, DownloadPhase::Downloading(_)),
                op.is_live,
                op.folder_path.clone(),
                op.file_name.clone(),
            )
        };
        if downloading && !is_live {
            if let Some(stem) = std::path::Path::new(&file_name)
                .file_stem()
                .and_then(|s| s.to_str())
            {
                crate::download::engine::cleanup_partials(&folder, stem);
            }
        }
    }

}

pub fn make_qr_texture(ctx: &egui::Context, data: &str) -> Option<egui::TextureHandle> {
    let code = qrcode::QrCode::new(data.as_bytes()).ok()?;
    let modules = code.width();
    let colors = code.to_colors();
    let quiet = 4usize;
    let scale = 6usize;
    let dim = (modules + quiet * 2) * scale;
    let mut rgba = vec![255u8; dim * dim * 4];
    for y in 0..modules {
        for x in 0..modules {
            if colors[y * modules + x] == qrcode::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let idx = (py * dim + px) * 4;
                        rgba[idx] = 0;
                        rgba[idx + 1] = 0;
                        rgba[idx + 2] = 0;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([dim, dim], &rgba);
    Some(ctx.load_texture("qr_code", img, egui::TextureOptions::NEAREST))
}

/// O símbolo da marca em branco: quem desenha pinta com a cor do tema.
pub fn load_brand_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    load_logo(ctx, "brand_logo", include_bytes!("../assets/brand/simbolo-mascara.png"), 408)
}

/// O nome no letreiro da marca, também em branco.
pub fn load_wordmark_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    load_logo(ctx, "brand_wordmark", include_bytes!("../assets/brand/palavra-mascara.png"), 484)
}

pub fn load_connection_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/LUMEN CONNECTION.png");
    load_logo(ctx, "lumen_connection_logo", bytes, 128)
}

/// Reduz antes de subir: a arte original passa do limite de textura de placas
/// antigas (2048), e desenhada pequena sem mipmap fica serrilhada.
fn load_logo(ctx: &egui::Context, name: &str, bytes: &[u8], max: u32) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.resize(max, max, image::imageops::FilterType::Lanczos3).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, &img);
    // Com mipmap, a mesma textura fica limpa na barra lateral e nas boas-vindas.
    let opts = egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    };
    Some(ctx.load_texture(name, color, opts))
}

pub fn load_texture_from_file(
    ctx: &egui::Context,
    path: &std::path::Path,
) -> Option<egui::TextureHandle> {
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.thumbnail(200, 200);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture(path.to_string_lossy(), color, egui::TextureOptions::LINEAR))
}
