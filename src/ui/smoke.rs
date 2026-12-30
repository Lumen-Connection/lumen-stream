//! Abre todas as telas sem janela, com entrada simulada. Pega o que teste de
//! função pura não pega: pânico ao desenhar, menu que não abre, texto cortado.

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

use crate::app::{App, TAB_ORDER, Tab};
use crate::music::library::NewTrack;
use crate::ui::i18n::Lang;
use crate::ui::settings_tab::Section;

struct Harness {
    ctx: egui::Context,
    app: App,
    size: egui::Vec2,
    time: f64,
    /// Pedidos feitos à janela no último quadro.
    commands: Vec<egui::ViewportCommand>,
    _rt: tokio::runtime::Runtime,
    /// Os testes daqui dividem o banco: um de cada vez.
    _turn: std::sync::MutexGuard<'static, ()>,
}

static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Harness {
    fn new() -> Self {
        // Um teste que falhou não pode travar os outros.
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Runtime::new().unwrap();
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        let mut app = {
            let _in = rt.enter();
            App::new(&ctx)
        };
        app.config.onboarded = true;
        app.apply_theme(&ctx);
        for i in 0..30 {
            app.music
                .lib
                .add_track(&NewTrack {
                    title: format!("Faixa {i}"),
                    artist: format!("Artista {}", i % 4),
                    album: format!("Álbum {}", i % 5),
                    path: format!("/nada/{i}.mp3"),
                    duration_ms: 200_000,
                    liked: i % 3 == 0,
                    ..Default::default()
                })
                .unwrap();
        }
        let mut h = Harness { ctx, app, size: vec2(1280.0, 800.0), time: 0.0, commands: vec![], _rt: rt, _turn: turn };
        h.app.music.tick(&h.ctx, None, false);
        h
    }

    /// Um quadro. Devolve os textos que apareceram, com o lugar de cada um.
    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let _in = self._rt.enter();
        // No app de verdade, `logic` faz isto antes de cada `ui`.
        self.app.music.tick(&self.ctx, None, false);
        let app = &mut self.app;
        let out = self.ctx.run_ui(input, |ui| crate::ui::dashboard::render(app, ui));
        self.commands = out.viewport_output[&egui::ViewportId::ROOT].commands.clone();
        let mut texts = Vec::new();
        for s in &out.shapes {
            collect(&s.shape, s.clip_rect, &mut texts);
        }
        out.drop_without_applying_deltas();
        texts
    }

    fn click(&mut self, at: Pos2, button: PointerButton) -> Vec<(String, Rect)> {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(vec![]);
        self.frame(vec![])
    }

    fn find(&mut self, text: &str) -> Pos2 {
        let all = self.frame(vec![]);
        let hit = all.iter().find(|(t, _)| t.contains(text));
        hit.unwrap_or_else(|| panic!("“{text}” não está na tela: {:?}", all.iter().map(|x| &x.0).collect::<Vec<_>>())).1.center()
    }

    fn find_exact(&mut self, text: &str) -> Pos2 {
        let all = self.frame(vec![]);
        // O de cima da pilha: um diálogo é desenhado depois da tela.
        let hit = all.iter().rev().find(|(t, _)| t == text);
        hit.unwrap_or_else(|| panic!("“{text}” não está na tela: {:?}", all.iter().map(|x| &x.0).collect::<Vec<_>>())).1.center()
    }

    fn key(&mut self, key: egui::Key) {
        let press = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(vec![]);
    }

    /// Uma música de verdade, para o que grava no arquivo.
    fn wav(&mut self, dir: &std::path::Path, title: &str, artist: &str) -> (i64, String) {
        let file = dir.join(format!("{}.wav", title.replace(['/', '"', ':'], "-")));
        let mut wav = b"RIFF\x24\x10\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\x10\0\0".to_vec();
        wav.resize(44 + 0x1000, 0);
        std::fs::write(&file, wav).unwrap();
        let path = file.to_string_lossy().to_string();
        let new = NewTrack { title: title.into(), artist: artist.into(), path: path.clone(), duration_ms: 90_000, ..Default::default() };
        let (id, _) = self.app.music.lib.add_track(&new).unwrap();
        self.frame(vec![]);
        (id, path)
    }

    /// O que o app faz fora da tela, até o trabalho em lote terminar.
    fn settle(&mut self) {
        for _ in 0..200 {
            super::batch::tick(&mut self.app, &self.ctx.clone());
            self.frame(vec![]);
        }
    }

    fn overflows(&mut self) {
        self.frame(vec![]);
        for (t, r) in self.frame(vec![]) {
            assert!(r.max.x <= self.size.x + 1.0, "“{t}” sai da janela ({r:?})");
        }
    }
}

fn collect(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
        egui::Shape::Text(t) => {
            let r = t.visual_bounding_rect();
            if clip.intersects(r) {
                out.push((t.galley.text().to_string(), r));
            }
        }
        _ => {}
    }
}

fn has(texts: &[(String, Rect)], s: &str) -> bool {
    texts.iter().any(|(t, _)| t.contains(s))
}

#[test]
fn opening_shows_the_error_and_fits_the_smallest_window() {
    let mut h = Harness::new();
    *h.app.engine_error.lock().unwrap() = Some("sem rede ".repeat(40));
    for size in [vec2(1280.0, 800.0), vec2(700.0, 450.0)] {
        for _ in 0..3 {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
            let app = &mut h.app;
            let out = h.ctx.run_ui(input, |ui| app.render_loading(ui));
            let mut texts = Vec::new();
            for s in &out.shapes {
                collect(&s.shape, s.clip_rect, &mut texts);
            }
            out.drop_without_applying_deltas();
            assert!(has(&texts, "Tentar de novo") && has(&texts, "Abrir o log"));
            for (t, r) in &texts {
                assert!(r.max.x <= size.x && r.max.y <= size.y, "“{t}” sai da janela ({r:?})");
            }
        }
    }
}

#[test]
fn every_screen_draws_and_the_main_flows_work() {
    let mut h = Harness::new();

    // Todas as abas, nos dois idiomas, dois tamanhos e com a lista aberta ou não.
    for size in [vec2(1440.0, 860.0), vec2(700.0, 450.0)] {
        h.size = size;
        for lang in [Lang::Pt, Lang::En] {
            h.app.config.lang = lang;
            for tab in TAB_ORDER {
                h.app.go(tab);
                h.frame(vec![]);
                let texts = h.frame(vec![]);
                assert!(!texts.is_empty(), "{tab:?} não desenhou nada");
            }
            h.app.go(Tab::Settings);
            for s in [Section::Look, Section::Sound, Section::Library, Section::Downloads, Section::System] {
                h.app.settings_section = s;
                h.frame(vec![]);
                h.frame(vec![]);
            }
        }
    }
    h.size = vec2(1440.0, 860.0);
    h.app.config.lang = Lang::Pt;

    // Nada passa da borda direita na janela mínima.
    h.size = vec2(700.0, 450.0);
    for tab in TAB_ORDER {
        h.app.settings_section = Section::Look;
        h.app.go(tab);
        h.frame(vec![]);
        for (t, r) in h.frame(vec![]) {
            assert!(r.max.x <= h.size.x + 1.0, "{tab:?}: “{t}” sai da janela ({r:?})");
        }
    }
    h.size = vec2(1440.0, 860.0);

    // Tocar pela lista abre a barra e monta a fila.
    h.app.go(Tab::Songs);
    h.frame(vec![]);
    let row = h.find("Faixa 20");
    h.click(row, PointerButton::Primary);
    h.click(row, PointerButton::Primary);
    let id = h.app.music.tracks.iter().find(|t| t.title == "Faixa 20").unwrap().id;
    assert_eq!(h.app.music.queue.current, Some(id), "clique duplo toca");
    h.app.config.queue_panel = true;
    let texts = h.frame(vec![]);
    assert!(has(&texts, "Tocando agora") && has(&texts, "A seguir, de Biblioteca"));

    // Botão direito: menu, submenu e "tocar a seguir".
    let row = h.find("Faixa 25");
    let menu = h.click(row, PointerButton::Secondary);
    assert!(has(&menu, "Tocar a seguir") && has(&menu, "Tirar da biblioteca"), "o menu não abriu");
    let at = h.find("Tocar a seguir");
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.music.queue.user.len(), 1);
    assert!(has(&h.frame(vec![]), "Sua fila"));

    // Criar playlist pelo diálogo.
    h.app.go(Tab::Playlists);
    h.frame(vec![]);
    let at = h.find("Nova playlist");
    h.click(at, PointerButton::Primary);
    h.frame(vec![Event::Text("Viagem".into())]);
    let at = h.find_exact("Criar");
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.music.playlists.len(), 1);
    assert_eq!(h.app.music.playlists[0].name, "Viagem");
    assert!(has(&h.frame(vec![]), "Playlist vazia"));

    // Na lateral só entra o que for fixado, pelo botão direito, e sai do mesmo jeito.
    h.app.go(Tab::Playlists);
    let on_side = |h: &mut Harness| {
        let all = h.frame(vec![]);
        all.into_iter().find(|(t, r)| t == "Viagem" && r.max.x < 240.0).map(|x| x.1.center())
    };
    assert_eq!(on_side(&mut h), None, "playlist solta na lateral");
    h.app.lib.open_playlist = None;
    let card = h.find("Viagem");
    h.click(card, PointerButton::Secondary);
    let at = h.find("Fixar na barra lateral");
    h.click(at, PointerButton::Primary);
    let side = on_side(&mut h).expect("fixada tem de aparecer");
    h.click(side, PointerButton::Secondary);
    let at = h.find("Tirar da barra lateral");
    h.click(at, PointerButton::Primary);
    assert_eq!(on_side(&mut h), None);

    // Tela cheia, com a capa e em vinil.
    h.app.player_ui.fullscreen = true;
    for vinyl in [false, true] {
        h.app.config.vinyl = vinyl;
        for size in [vec2(1440.0, 860.0), vec2(700.0, 450.0)] {
            h.size = size;
            h.frame(vec![]);
            assert!(has(&h.frame(vec![]), "Faixa 20"));
        }
    }
    // Temas com cenário: barra de baixo e tela cheia, larga e estreita.
    for id in ["blue-hour", "yellow-fog", "red-heist", "reactor", "night-city", "sand-plague"] {
        h.app.config.palette_dark = id.into();
        h.app.apply_theme(&h.ctx);
        assert!(h.app.skin().is_some(), "{id} sem cenário");
        for fullscreen in [false, true] {
            h.app.player_ui.fullscreen = fullscreen;
            for size in [vec2(1440.0, 860.0), vec2(700.0, 450.0)] {
                h.size = size;
                h.frame(vec![]);
                assert!(has(&h.frame(vec![]), "Faixa 20"));
            }
        }
    }
    h.app.config.palette_dark = crate::ui::palettes::DEFAULT_DARK.into();
    h.app.apply_theme(&h.ctx);
    h.app.player_ui.fullscreen = false;
    h.size = vec2(1440.0, 860.0);

    // Escolher um tema claro troca o modo e as cores na hora.
    h.app.settings_section = Section::Look;
    h.app.go(Tab::Settings);
    h.frame(vec![]);
    let at = h.find("Claros");
    h.click(at, PointerButton::Primary);
    let name = crate::ui::palettes::BUILT_IN.iter().filter(|p| !p.seed.is_dark()).nth(1).unwrap();
    let at = h.find(name.name);
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.config.palette_light, name.id);
    assert!(h.app.restyle && !h.app.config.is_dark(true));
}

#[test]
fn editing_a_song_changes_the_file_the_list_and_the_cover() {
    use crate::music::covers::{Art, read_art};
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("gravação.wav");
    let mut wav = b"RIFF\x24\x10\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\x10\0\0".to_vec();
    wav.resize(44 + 0x1000, 0);
    std::fs::write(&song, wav).unwrap();
    let path = song.to_string_lossy().to_string();
    let new = NewTrack { title: "Sem nome".into(), path: path.clone(), ..Default::default() };
    let (id, _) = h.app.music.lib.add_track(&new).unwrap();
    h.frame(vec![]);
    let png = dir.path().join("foto.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([0, 120, 90, 128])).save(&png).unwrap();

    h.app.open_tag_editor(path.clone());
    for size in [vec2(700.0, 450.0), vec2(1280.0, 800.0)] {
        h.size = size;
        h.frame(vec![]);
        let all = h.frame(vec![]);
        for s in ["Editar música", "Trocar capa…", "Detectar BPM", "Salvar"] {
            let r = all.iter().find(|(t, _)| t == s).unwrap_or_else(|| panic!("falta “{s}”")).1;
            assert!(r.min.y >= 0.0 && r.max.y <= size.y, "“{s}” fora da janela de {size}: {r:?}");
        }
        assert!(!has(&all, "Tirar capa"), "não há capa para tirar");
    }
    let ctx = h.ctx.clone();
    let ed = h.app.tag_editor.as_mut().unwrap();
    assert_eq!(ed.t.title, "Sem nome", "começa pelo que a biblioteca mostra");
    ed.t.title = "Canção da praça".into();
    ed.t.artist = "Os Vagões".into();
    assert!(!super::tag_editor::set_cover(&ctx, ed, &song), "áudio não é imagem");
    assert!(super::tag_editor::set_cover(&ctx, ed, &png));
    // Antes de virar capa, a imagem é enquadrada; cabe na janela mínima.
    for size in [vec2(700.0, 450.0), vec2(1280.0, 800.0)] {
        h.size = size;
        h.frame(vec![]);
        let all = h.frame(vec![]);
        for s in ["Usar esta capa", "Centralizar", "Voltar"] {
            let r = all.iter().find(|(t, _)| t == s).unwrap_or_else(|| panic!("falta “{s}”")).1;
            assert!(r.min.y >= 0.0 && r.max.y <= size.y, "“{s}” fora da janela de {size}: {r:?}");
        }
    }
    let at = h.find("Usar esta capa");
    h.click(at, PointerButton::Primary);
    let shown = h.frame(vec![]);
    assert!(has(&shown, "Tirar capa") && has(&shown, "Ajustar enquadramento"));
    let at = h.find("Salvar");
    h.click(at, PointerButton::Primary);
    assert!(h.app.tag_editor.is_none());
    let t = h.app.music.track(id).unwrap();
    assert_eq!((t.title.as_str(), t.artist.as_str()), ("Canção da praça", "Os Vagões"));
    assert_eq!(crate::download::engine::read_audio_tags(&path).title, "Canção da praça");
    assert!(read_art(&Art::Track(path.clone())).is_some());

    // Desistir não mexe em nada; tirar a capa, tira.
    h.app.open_tag_editor(path.clone());
    h.app.tag_editor.as_mut().unwrap().t.title = "Outra".into();
    h.frame(vec![]);
    let at = h.find("Cancelar");
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.music.track(id).unwrap().title, "Canção da praça");
    h.app.open_tag_editor(path.clone());
    for _ in 0..40 {
        if has(&h.frame(vec![]), "Tirar capa") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for s in ["Tirar capa", "Salvar"] {
        let at = h.find(s);
        h.click(at, PointerButton::Primary);
    }
    assert!(read_art(&Art::Track(path)).is_none());
}

#[test]
fn a_song_can_be_edited_from_the_home_screen() {
    let mut h = Harness::new();
    h.size = vec2(1440.0, 1800.0);
    // Sem álbum: vira um cartão só dela em "Adicionadas há pouco".
    let new = NewTrack { title: "Solta".into(), path: "/nada/solta.mp3".into(), ..Default::default() };
    let (id, _) = h.app.music.lib.add_track(&new).unwrap();
    h.app.go(Tab::Home);
    h.frame(vec![]);
    let card = |h: &mut Harness| {
        let all = h.frame(vec![]);
        // O mesmo nome está no destaque do topo; o cartão é o de baixo.
        let found = all.iter().filter(|(t, _)| t == "Solta").map(|x| x.1.center());
        found.max_by(|a, b| a.y.total_cmp(&b.y)).expect("o cartão da música")
    };

    let at = card(&mut h);
    h.click(at, PointerButton::Secondary);
    let item = h.find("Editar música e capa");
    h.click(item, PointerButton::Primary);
    assert!(h.app.tag_editor.is_some(), "botão direito no cartão");
    h.app.tag_editor = None;
    h.frame(vec![]);

    let at = card(&mut h);
    h.frame(vec![Event::PointerMoved(at)]);
    let all = h.frame(vec![]);
    let pencils = all.iter().filter(|(t, _)| t == egui_phosphor::regular::PENCIL_SIMPLE);
    let pencil = pencils.map(|x| x.1.center()).max_by(|a, b| a.y.total_cmp(&b.y)).expect("o lápis");
    assert!(pencil.distance(at) < 260.0, "o lápis é o da capa, não o dos atalhos");
    h.click(pencil, PointerButton::Primary);
    assert!(h.app.tag_editor.is_some(), "lápis na capa");
    assert!(h.app.music.queue.current.is_none(), "editar não toca a música");
    h.app.music.lib.remove_track(id);
}

#[test]
fn a_file_that_cannot_hold_a_cover_still_gets_one() {
    use crate::music::covers::{Art, own_cover, read_art};
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    // Começo de um WebM: o app toca pelo ffmpeg, mas não grava etiquetas nele.
    let song = dir.path().join("faixa.webm");
    std::fs::write(&song, b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01webm").unwrap();
    let path = song.to_string_lossy().to_string();
    let new = NewTrack { title: "Em WebM".into(), path: path.clone(), ..Default::default() };
    let (id, _) = h.app.music.lib.add_track(&new).unwrap();
    h.frame(vec![]);
    let png = dir.path().join("foto.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([10, 20, 30, 255])).save(&png).unwrap();
    h.app.open_tag_editor(path.clone());
    let ctx = h.ctx.clone();
    assert!(super::tag_editor::set_cover(&ctx, h.app.tag_editor.as_mut().unwrap(), &png));
    h.frame(vec![]);
    for button in ["Usar esta capa", "Salvar"] {
        let at = h.find(button);
        h.click(at, PointerButton::Primary);
    }
    assert!(own_cover(&path).exists() && read_art(&Art::Track(path.clone())).is_some());
    assert!(has(&h.frame(vec![]), "Capa salva no Volumen"), "sem mensagem de erro");
    let _ = std::fs::remove_file(own_cover(&path));
    h.app.music.lib.remove_track(id);
}

#[test]
fn transcription_of_a_library_song_lives_only_in_the_converter() {
    use crate::app::DownloadPhase;
    let mut h = Harness::new();
    let started = |h: &mut Harness| {
        let changed = h.app.operation.lock().unwrap().phase != DownloadPhase::Idle;
        h.app.operation.lock().unwrap().phase = DownloadPhase::Idle;
        changed
    };
    h.size = vec2(1440.0, 1400.0);
    h.app.go(Tab::Converter);
    h.frame(vec![]);
    let all = h.frame(vec![]);
    assert!(has(&all, "Transcrever uma música"));
    let at = all.iter().find(|(t, _)| t == egui_phosphor::regular::TEXT_ALIGN_LEFT).expect("linha na lista").1.center();
    h.click(at, PointerButton::Primary);
    assert!(started(&mut h), "pelo Converter");

    // Com uma música tocando, o Converter a oferece; o player não ganha botão.
    let ids: Vec<i64> = h.app.music.tracks.iter().map(|t| t.id).collect();
    h.app.music.play_all(ids, "Teste");
    h.frame(vec![]);
    let all = h.frame(vec![]);
    assert!(all.iter().all(|(t, _)| t != egui_phosphor::regular::ARTICLE), "botão fora do Converter");
    let at = h.find("Transcrever a que está tocando");
    h.click(at, PointerButton::Primary);
    assert!(started(&mut h), "a que está tocando");
}

#[test]
fn reviewed_lrc_is_saved_beside_the_song_only_on_confirm() {
    let mut h = Harness::new();
    h.size = vec2(1440.0, 1000.0);
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("musica.mp3");
    std::fs::write(&song, b"x").unwrap();
    h.app.lrc_draft = Some(super::lrc_editor::LrcDraft { song: song.clone(), text: "[00:01.00]oi".into() });
    h.frame(vec![]);
    assert!(has(&h.frame(vec![]), "Revisar a letra sincronizada"));
    assert!(!song.with_extension("lrc").exists(), "nada gravado antes de confirmar");
    h.app.lrc_draft.as_mut().unwrap().text = "[00:02.00]corrigido".into();
    let at = h.find("Salvar na música");
    h.click(at, PointerButton::Primary);
    h.frame(vec![]);
    assert!(h.app.lrc_draft.is_none());
    assert_eq!(std::fs::read_to_string(song.with_extension("lrc")).unwrap(), "[00:02.00]corrigido\n");
}

#[test]
fn fullscreen_leaves_the_maximized_state_and_gives_it_back() {
    use egui::ViewportCommand as Cmd;
    let mut h = Harness::new();
    let run = |h: &mut Harness, maximized: bool, on: bool| {
        let mut input = RawInput::default();
        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().maximized = Some(maximized);
        let app = &mut h.app;
        let out = h.ctx.run_ui(input, |ui| app.set_fullscreen(ui.ctx(), on));
        let mut sent = out.viewport_output[&egui::ViewportId::ROOT].commands.clone();
        // O egui manda outros comandos por conta própria (o do tema, no primeiro quadro).
        sent.retain(|c| matches!(c, Cmd::Maximized(_) | Cmd::Fullscreen(_)));
        out.drop_without_applying_deltas();
        sent
    };
    assert_eq!(run(&mut h, true, true), [Cmd::Maximized(false), Cmd::Fullscreen(true)]);
    assert_eq!(run(&mut h, false, false), [Cmd::Fullscreen(false), Cmd::Maximized(true)]);
    assert_eq!(run(&mut h, false, true), [Cmd::Fullscreen(true)]);
    assert_eq!(run(&mut h, false, false), [Cmd::Fullscreen(false)]);
}

/// A moldura é nossa: se um destes quebrar, a janela não fecha ou não anda.
#[test]
fn own_title_bar_controls_the_window() {
    use egui::ViewportCommand as Cmd;
    let mut h = Harness::new();
    let sent = |h: &mut Harness, at: Pos2, to: Option<Pos2>| {
        let press = |at, pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut all = vec![];
        let mut steps = vec![vec![Event::PointerMoved(at)], vec![press(at, true)]];
        steps.extend(to.map(|p| vec![Event::PointerMoved(p)]));
        steps.push(vec![press(to.unwrap_or(at), false)]);
        for events in steps {
            h.frame(events);
            all.append(&mut h.commands);
        }
        h.time += 1.0; // senão o próximo clique vira duplo
        h.frame(vec![]);
        all
    };
    for fullscreen_player in [false, true] {
        if fullscreen_player {
            let ids: Vec<i64> = h.app.music.tracks.iter().map(|t| t.id).collect();
            h.app.music.play_all(ids, "Teste");
            h.app.player_ui.fullscreen = true;
        }
        h.frame(vec![]);
        h.frame(vec![]);
        let x = h.size.x;
        assert!(sent(&mut h, Pos2::new(x - 23.0, 18.0), None).contains(&Cmd::Close));
        assert!(sent(&mut h, Pos2::new(x - 69.0, 18.0), None).contains(&Cmd::Maximized(true)));
        assert!(sent(&mut h, Pos2::new(x - 115.0, 18.0), None).contains(&Cmd::Minimized(true)));
        let free = Pos2::new(x / 2.0, 18.0);
        assert!(sent(&mut h, free, Some(free + vec2(40.0, 30.0))).contains(&Cmd::StartDrag));
        assert!(!sent(&mut h, free, None).contains(&Cmd::StartDrag), "um clique não arrasta");
        let corner = Pos2::new(x - 1.0, h.size.y - 1.0);
        assert!(sent(&mut h, corner, None).contains(&Cmd::BeginResize(egui::ResizeDirection::SouthEast)));
    }
    // Pela lateral também, sem roubar o clique da busca.
    h.app.player_ui.fullscreen = false;
    h.frame(vec![]);
    let logo = Pos2::new(120.0, 8.0);
    assert!(sent(&mut h, logo, Some(logo + vec2(0.0, 60.0))).contains(&Cmd::StartDrag));
    sent(&mut h, Pos2::new(200.0, 30.0), None);
    assert!(h.app.cmd_palette_open);
}

#[test]
fn volume_controls_shape_the_settings_from_the_player_button() {
    use crate::music::sound::{BANDS, BUILTIN, Level};
    let mut h = Harness::new();
    h.size = vec2(1440.0, 1000.0);
    h.app.config.sound = Default::default();
    let ids: Vec<i64> = h.app.music.tracks.iter().map(|t| t.id).collect();
    h.app.music.play_all(ids, "Teste");
    h.app.go(Tab::Home);
    h.frame(vec![]);
    let at = h.find(egui_phosphor::regular::SLIDERS_HORIZONTAL);
    h.click(at, PointerButton::Primary);
    assert!(h.app.active_tab == Tab::Settings && h.app.settings_section == Section::Sound);

    let at = h.find("Normalização de volume");
    h.click(at, PointerButton::Primary);
    let at = h.find("Alto");
    h.click(at, PointerButton::Primary);
    assert!(h.app.config.sound.normalize && h.app.config.sound.level == Level::Loud);

    let at = h.find("Equalizador");
    h.click(at, PointerButton::Primary);
    assert!(h.app.config.sound.eq_on);

    // Clicar acima do zero na coluna de 60 Hz reforça só essa faixa.
    let low = h.find("60Hz");
    let zero = h.find("0dB").y;
    let top = h.find("+12dB").y;
    h.click(Pos2::new(low.x, (zero + top) / 2.0), PointerButton::Primary);
    let gains = h.app.config.sound.gains;
    assert!((gains[0] - 6.0).abs() <= 1.0, "{gains:?}");
    assert_eq!(&gains[1..], &[0.0; BANDS - 1]);

    let at = h.find("Salvar predefinição");
    h.time += 1.0;
    h.click(at, PointerButton::Primary);
    let field = h.find("Nome da predefinição");
    h.click(field, PointerButton::Primary);
    h.frame(vec![Event::Text("Meu carro".into())]);
    let at = h.find("Salvar");
    let all = h.frame(vec![]);
    let save = all.iter().find(|(t, _)| t == "Salvar").map(|x| x.1.center()).unwrap_or(at);
    h.click(save, PointerButton::Primary);
    assert_eq!(h.app.config.sound.presets.len(), 1);
    assert_eq!(h.app.config.sound.presets[0].name, "Meu carro");
    assert!(h.frame(vec![]).iter().any(|(t, _)| t == "Meu carro"), "a caixa mostra o nome");

    let at = h.find("Redefinir");
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.config.sound.gains, [0.0; BANDS]);
    assert!(h.frame(vec![]).iter().any(|(t, _)| t == BUILTIN[0].pt));

    // Na janela mínima, nada passa da borda.
    h.size = vec2(700.0, 450.0);
    h.frame(vec![]);
    for (t, r) in h.frame(vec![]) {
        assert!(r.max.x <= h.size.x + 1.0, "“{t}” sai da janela ({r:?})");
    }
    h.app.config.sound = Default::default();
    h.app.music.set_sound(Default::default());
}

#[test]
fn the_clip_takes_the_place_of_the_song_and_gives_it_back() {
    use crate::music::clip::Clip;
    let dir = tempfile::tempdir().unwrap();
    let same = dir.path().join("igual.mp4");
    std::fs::write(&same, "x").unwrap();
    let mut h = Harness::new();
    // O banco é dividido: outros testes deixam faixas sem duração nele.
    let ids: Vec<i64> = h.app.music.tracks.iter().filter(|t| t.duration_ms == 200_000).map(|t| t.id).take(3).collect();
    h.app.music.play_all(ids, "Teste");
    h.app.player_ui.fullscreen = true;
    h.app.music.seek(60_000);

    // Outra duração: o clipe começa do início e a música volta de onde parou.
    h.app.music.show_clip(Clip::fake("/nada/longo.mp4", 260_000));
    assert_eq!((h.app.music.position_ms(), h.app.music.duration_ms()), (0, 260_000));
    assert_eq!(h.app.music.song_position_ms(), None, "a letra não segue outro tempo");
    h.app.music.seek(230_000);
    assert_eq!(h.app.music.position_ms(), 230_000, "o limite é o do clipe");
    for size in [vec2(1440.0, 860.0), vec2(700.0, 450.0)] {
        h.size = size;
        h.frame(vec![]);
        let texts = h.frame(vec![]);
        assert!(has(&texts, "Clipe") && has(&texts, "Música") && has(&texts, "4:20"), "{texts:?}");
    }
    h.size = vec2(1440.0, 860.0);
    let at = h.find("Música");
    h.click(at, PointerButton::Primary);
    assert!(h.app.music.clip().is_none());
    assert_eq!((h.app.music.position_ms(), h.app.music.duration_ms()), (60_000, 200_000));

    // Mesma gravação: o ponto é um só. E o clipe escolhido volta com um clique.
    h.app.music.show_clip(Clip::fake(&same.to_string_lossy(), 200_900));
    h.app.music.seek(90_000);
    h.app.music.hide_clip();
    assert_eq!(h.app.music.position_ms(), 90_000);
    let at = h.find("Clipe");
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.music.clip().map(|c| c.duration_ms), Some(200_900));

    h.app.music.next();
    assert!(h.app.music.clip().is_none() && h.app.music.known_clip().is_none());

    // A ligação fica no banco, e tirá-la não apaga um arquivo da pessoa.
    h.app.music.prev();
    crate::music::library::bump();
    h.frame(vec![]);
    assert_eq!(h.app.music.known_clip().map(|c| c.duration_ms), Some(200_900));
    h.app.music.forget_clip();
    crate::music::library::bump();
    h.frame(vec![]);
    assert!(h.app.music.known_clip().is_none() && same.exists());
}

#[test]
fn looking_for_a_clip_sends_nothing_before_the_click() {
    use crate::music::clip::Clip;
    use crate::music::clip_search::{Found, Kind};
    use crate::ui::clip_finder;
    let mut h = Harness::new();
    let ids: Vec<i64> = h.app.music.tracks.iter().filter(|t| t.duration_ms == 200_000).map(|t| t.id).skip(5).take(2).collect();
    let track = ids[0];
    h.app.music.play_all(ids, "Teste");
    h.app.player_ui.fullscreen = true;
    let artist = h.app.music.current().unwrap().artist.clone();

    let at = h.find("Clipe");
    let texts = h.click(at, PointerButton::Primary);
    assert!(h.app.clip_finder.as_ref().unwrap().asked_nothing(), "abrir a janela não pesquisa");
    assert!(has(&texts, "Procurar no YouTube") && has(&texts, &format!("“{artist} - ")) && has(&texts, "official video”"), "{texts:?}");
    // Desligada, nem sem querer.
    h.app.config.clip_search = false;
    let at = h.find("Procurar no YouTube");
    let texts = h.click(at, PointerButton::Primary);
    assert!(h.app.clip_finder.as_ref().unwrap().asked_nothing() && has(&texts, "está desligada"));
    h.app.config.clip_search = true;

    let found = |i: usize| Found {
        id: format!("id{i}"),
        title: format!("Vídeo {i} com um título comprido o bastante para ser cortado na linha"),
        channel: "Canal".into(),
        duration_ms: 201_000,
        kind: Kind::Clip,
    };
    h.app.clip_finder.as_mut().unwrap().show_results((0..6).map(found).collect());
    for size in [vec2(700.0, 450.0), vec2(1440.0, 860.0)] {
        h.size = size;
        h.frame(vec![]);
        h.frame(vec![]);
        let texts = h.frame(vec![]);
        assert!(has(&texts, "Vídeo 0") && has(&texts, "Baixar") && has(&texts, "3:21"), "{texts:?}");
        assert!(texts.iter().all(|(_, r)| r.right() <= size.x + 1.0), "{texts:?}");
    }

    // Fechar durante o download só esconde; o botão mostra quanto falta.
    h.app.clip_finder.as_mut().unwrap().show_progress(0.43);
    assert!(clip_finder::close(&mut h.app) && !clip_finder::close(&mut h.app));
    h.frame(vec![]);
    assert!(has(&h.frame(vec![]), "Clipe 43%"));
    h.app.clip_finder.as_mut().unwrap().finish(Clip::fake("/nada/baixado.mp4", 201_000));
    clip_finder::tick(&mut h.app);
    assert!(h.app.clip_finder.is_none() && h.app.music.clip().is_some(), "pronto, toma o lugar da capa");

    // Trocou de música antes do fim: guarda, mas não interrompe a outra.
    h.app.music.forget_clip();
    clip_finder::open(&mut h.app);
    h.app.music.next();
    h.app.clip_finder.as_mut().unwrap().finish(Clip::fake("/nada/baixado.mp4", 201_000));
    clip_finder::tick(&mut h.app);
    assert!(h.app.music.clip().is_none());
    h.app.music.prev();
    assert_eq!(h.app.music.queue.current, Some(track));
    assert!(h.app.music.known_clip().is_some());
    h.app.music.forget_clip();
}

#[test]
fn smart_playlists_open_from_the_playlists_screen() {
    let mut h = Harness::new();
    h.app.go(Tab::Playlists);
    h.frame(vec![]);
    let texts = h.frame(vec![]);
    for name in ["Sua semana", "Mais tocadas", "Adicionadas há pouco", "Curtidas esquecidas", "Nunca ouvidas"] {
        assert!(has(&texts, name), "falta “{name}”");
    }
    let card = h.find("Nunca ouvidas");
    let texts = h.click(card, PointerButton::Primary);
    assert_eq!(h.app.lib.open_smart, Some(crate::music::smart::Smart::Unheard));
    assert!(has(&texts, "Faixa 29"), "lista as músicas");
    // Voltar pela barra lateral fecha a lista.
    h.app.go(Tab::Playlists);
    assert!(h.app.lib.open_smart.is_none());
}

#[test]
fn a_recap_with_time_but_no_counted_song_explains_itself() {
    let mut h = Harness::new();
    h.app.music.lib.conn.execute("DELETE FROM plays", []).unwrap();
    let id = h.app.music.tracks.iter().find(|t| t.title == "Faixa 3").unwrap().id;
    h.app.music.lib.add_play(id, crate::music::library::now_ms(), 61_000, 0);
    h.app.go(Tab::Recap);
    h.frame(vec![]);
    let texts = h.frame(vec![]);
    for expected in ["1 min", "Nenhuma música contou ainda", "Tocar no aleatório"] {
        assert!(has(&texts, expected), "falta “{expected}”");
    }
    assert!(!has(&texts, "Salvar como PNG"), "não há o que compartilhar");
    assert!(!has(&texts, "reproduções"), "totais zerados não aparecem");
}

#[test]
fn the_recap_is_reached_from_home_and_exports_the_card() {
    let mut h = Harness::new();
    // O banco é o mesmo entre os testes: começa de um histórico conhecido.
    h.app.music.lib.conn.execute("DELETE FROM plays", []).unwrap();
    h.app.go(Tab::Home);
    h.frame(vec![]);
    assert!(!has(&h.frame(vec![]), "retrospectiva"), "sem histórico, sem faixa no Início");

    let id = h.app.music.tracks.iter().find(|t| t.title == "Faixa 3").unwrap().id;
    let now = crate::music::library::now_ms();
    h.app.music.lib.add_play(id, now, 125_000, 1);
    h.app.music.lib.add_play(id, now, 125_000, 1);
    h.frame(vec![]);
    let open = h.find("Sua retrospectiva de");
    let texts = h.click(open, PointerButton::Primary);
    assert_eq!(h.app.active_tab, Tab::Recap);
    for expected in ["Faixa 3", "Artista 3", "Álbum 3", "4 min", "reproduções", "de música em", "Salvar como PNG"] {
        assert!(has(&texts, expected), "falta “{expected}”");
    }

    // Os dois idiomas, janela mínima e o ano.
    h.size = vec2(700.0, 450.0);
    h.app.config.lang = Lang::En;
    h.app.recap.period = Some(crate::music::history::Period::Year { year: 2001 });
    h.frame(vec![]);
    let texts = h.frame(vec![]);
    assert!(has(&texts, "Nothing played in 2001"), "período passado, sem convite para tocar");
    assert!(!has(&texts, "Shuffle my library") && !has(&texts, "Save as PNG"));
    h.app.recap.period = None;
    h.app.config.lang = Lang::Pt;
    h.size = vec2(1280.0, 800.0);
    h.frame(vec![]);

    // Exportar: o cartão toma a tela e a foto é pedida à janela.
    let save = h.find("Salvar como PNG");
    h.click(save, PointerButton::Primary);
    assert!(h.app.recap.exporting());
    // Escape desiste sem abrir o diálogo de salvar.
    let escape = Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![escape]);
    h.frame(vec![]);
    assert!(!h.app.recap.exporting());
}

#[test]
fn a_song_can_be_edited_from_the_player_wherever_it_shows() {
    let mut h = Harness::new();
    h.size = vec2(1440.0, 860.0);
    let ids: Vec<i64> = h.app.music.tracks.iter().filter(|t| t.duration_ms == 200_000).map(|t| t.id).take(6).collect();
    h.app.music.play_all(ids.clone(), "Teste");
    let title = h.app.music.current().unwrap().title.clone();
    let next = h.app.music.track(ids[1]).unwrap().title.clone();
    h.app.go(Tab::Settings);
    h.app.config.queue_panel = false;

    // Barra de baixo: no título e na capa, que fica à esquerda dele.
    h.frame(vec![]);
    let on_title = h.find_exact(&title);
    let left = |h: &mut Harness, t: &str| h.frame(vec![]).into_iter().filter(|x| x.0 == t).map(|x| x.1.min.x).fold(f32::MAX, f32::min);
    let on_cover = Pos2::new(left(&mut h, &title) - 30.0, 860.0 - 40.0);
    for at in [on_title, on_cover] {
        let menu = h.click(at, PointerButton::Secondary);
        assert!(has(&menu, "Editar música e capa…"), "botão direito na barra em {at:?}");
        assert!(!h.app.player_ui.fullscreen, "o direito não abre a tela cheia");
        h.key(egui::Key::Escape);
    }

    // Tela cheia: lápis, título, capa grande e a fila, inclusive quem não toca.
    h.app.player_ui.fullscreen = true;
    h.frame(vec![]);
    let pencil = h.find_exact(egui_phosphor::regular::PENCIL_SIMPLE);
    h.click(pencil, PointerButton::Primary);
    assert!(h.app.tag_editor.is_some(), "lápis da tela cheia");
    assert!(has(&h.frame(vec![]), "Editar música"));
    h.app.tag_editor = None;
    h.frame(vec![]);
    for at in [Pos2::new(400.0, 300.0), h.find_exact(&next)] {
        let menu = h.click(at, PointerButton::Secondary);
        assert!(has(&menu, "Editar música e capa…"), "botão direito na tela cheia em {at:?}");
        h.key(egui::Key::Escape);
    }
    assert_eq!(h.app.music.queue.current, Some(ids[0]), "nada disso troca a música");
    // Na fila, quem é editado é quem foi clicado.
    let at = h.find_exact(&next);
    h.click(at, PointerButton::Secondary);
    let item = h.find("Editar música e capa…");
    h.click(item, PointerButton::Primary);
    assert_eq!(h.app.tag_editor.as_ref().unwrap().t.title, next);
}

#[test]
fn many_songs_change_together_and_go_back() {
    use crate::music::covers::embedded;
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let songs: Vec<(i64, String)> = ["JENNIE - ZEN (Official Video)", "Solo"].iter().map(|t| h.wav(dir.path(), t, "JENNIE")).collect();
    let ids: Vec<i64> = songs.iter().map(|s| s.0).collect();
    h.app.open_tag_editor(songs[0].1.clone());
    let mut ed = h.app.tag_editor.take().unwrap();
    ed.t.genre = "K-pop".into();
    h.app.save_tags(ed);
    h.frame(vec![]);
    assert_eq!(h.app.music.track(ids[0]).unwrap().genre, "K-pop", "o editor atualiza o gênero na biblioteca");

    // Só o que foi preenchido muda.
    let png = dir.path().join("foto.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([0, 120, 90, 255])).save(&png).unwrap();
    super::batch::open_edit(&mut h.app, ids.clone());
    for size in [vec2(700.0, 450.0), vec2(1280.0, 800.0)] {
        h.size = size;
        h.overflows();
        let at = h.find("Aplicar em 2");
        assert!(at.y < size.y, "o botão cabe na janela");
    }
    let ctx = h.ctx.clone();
    let ed = h.app.batch.edit.as_mut().unwrap();
    assert_eq!((ed.artist.value.as_str(), ed.genre.value.as_str()), ("JENNIE", ""), "gêneros diferentes ficam em branco");
    ed.album.value = "Ruby".into();
    ed.year.value = "2025".into();
    assert!(super::batch::set_cover(&ctx, ed, &png));
    let at = h.find("Aplicar em 2");
    h.click(at, PointerButton::Primary);
    h.settle();
    for (id, path) in &songs {
        let t = h.app.music.track(*id).unwrap();
        assert_eq!((t.album.as_str(), t.year, t.artist.as_str()), ("Ruby", 2025, "JENNIE"));
        let tags = crate::download::engine::read_audio_tags(path);
        assert_eq!((tags.album.as_str(), tags.year.as_str()), ("Ruby", "2025"));
        assert!(embedded(std::path::Path::new(path)).is_some());
    }
    assert_eq!(h.app.music.track(ids[0]).unwrap().genre, "K-pop", "o que não foi tocado fica");

    // Limpar títulos mostra antes, e grava só ao confirmar.
    super::batch::open_clean(&mut h.app, Some(ids.clone()));
    let texts = h.frame(vec![]);
    let texts = if texts.is_empty() { h.frame(vec![]) } else { h.frame(vec![]) };
    assert!(has(&texts, "ZEN — JENNIE") && has(&texts, "Limpar 1 títulos"), "{texts:?}");
    assert!(h.app.music.track(ids[0]).unwrap().title.contains("Official"));
    let at = h.find("Limpar 1 títulos");
    h.click(at, PointerButton::Primary);
    h.settle();
    assert_eq!(h.app.music.track(ids[0]).unwrap().title, "ZEN");

    // Desfaz a limpeza e depois a edição, cada uma por vez.
    for _ in 0..2 {
        let (batch, _) = h.app.music.lib.last_undo().unwrap();
        super::batch::undo(&mut h.app, batch);
        h.settle();
    }
    let t = h.app.music.track(ids[0]).unwrap().clone();
    assert_eq!((t.title.as_str(), t.album.as_str(), t.year, t.genre.as_str()), ("JENNIE - ZEN (Official Video)", "", 0, "K-pop"));
    for (_, path) in &songs {
        assert_eq!(crate::download::engine::read_audio_tags(path).album, "");
        assert!(embedded(std::path::Path::new(path)).is_none(), "a capa que não existia sai");
    }
    assert!(h.app.music.lib.last_undo().is_none());
    for id in ids {
        h.app.music.lib.remove_track(id);
    }
}

#[test]
fn searching_shows_people_songs_and_covers_and_opens_the_profile() {
    let mut h = Harness::new();
    h.app.music.lib.conn.execute("DELETE FROM artist_rules", []).unwrap();
    let add = |h: &mut Harness, title: &str, artist: &str| {
        let new = NewTrack { title: title.into(), artist: artist.into(), path: format!("/nada/{title}.mp3"), duration_ms: 200_000, ..Default::default() };
        h.app.music.lib.add_track(&new).unwrap().0
    };
    let mine = [add(&mut h, "Aperture", "Harry Styles"), add(&mut h, "As It Was", "Harry Styles"), add(&mut h, "Dueto", "Kali Uchis, Harry Styles")];
    h.app.go(Tab::Home);
    h.app.cmd_palette_open = true;
    h.app.cmd_query = "harry".into();
    for size in [vec2(700.0, 450.0), vec2(1280.0, 800.0)] {
        h.size = size;
        h.overflows();
    }
    let texts = h.frame(vec![]);
    for s in ["Artistas", "Harry Styles", "3 músicas", "As It Was"] {
        assert!(has(&texts, s), "falta “{s}” em {texts:?}");
    }
    // O X do campo fecha com um clique.
    let icon = egui_phosphor::regular::X;
    let close = texts.iter().find(|(s, r)| s == icon && r.max.y < 160.0 && r.max.x < 920.0).expect("falta o botão de fechar").1;
    h.click(close.center(), PointerButton::Primary);
    assert!(!h.app.cmd_palette_open, "o X fecha a busca");
    h.app.cmd_palette_open = true;
    h.app.cmd_query = "harry".into();
    h.frame(vec![]);
    // Seta e Enter: a segunda linha é uma música, a primeira é o artista.
    h.key(egui::Key::ArrowDown);
    assert_eq!(h.app.cmd_at, 1);
    h.key(egui::Key::ArrowUp);
    h.key(egui::Key::Enter);
    assert!(!h.app.cmd_palette_open);
    assert_eq!(h.app.lib.group.as_deref(), Some("Harry Styles"));
    let texts = h.frame(vec![]);
    for s in ["Aperture", "As It Was", "Participações", "Dueto", "3 músicas"] {
        assert!(has(&texts, s), "falta “{s}” no perfil");
    }
    h.size = vec2(700.0, 450.0);
    h.overflows();
    h.size = vec2(1280.0, 800.0);

    // Correção com desfazer.
    super::artist_page::fix(&mut h.app, super::artist_page::Fix::One("Kali Uchis, Harry Styles".into()));
    h.frame(vec![]);
    assert_eq!(h.app.music.artists.get("Harry Styles").unwrap().count(), 2);
    assert_eq!(h.app.music.track(mine[2]).unwrap().artist, "Kali Uchis, Harry Styles", "o texto do arquivo não muda");
    let undo = h.app.toasts.last().unwrap().undo.clone().unwrap();
    h.app.undo(undo);
    h.frame(vec![]);
    assert_eq!(h.app.music.artists.get("Harry Styles").unwrap().count(), 3);

    // Diálogos das correções, na janela mínima.
    use super::artist_page::Dialog;
    h.size = vec2(700.0, 450.0);
    h.app.lib.artist.dialog = Some(Dialog::Split { raw: "A & B".into(), names: "A\nB".into() });
    h.overflows();
    h.app.lib.artist.dialog = Some(Dialog::Merge { name: "Harry Styles".into(), query: "kali".into() });
    h.overflows();
    let at = h.find_exact(&format!("{}   Kali Uchis", egui_phosphor::regular::USER));
    h.click(at, PointerButton::Primary);
    assert!(h.app.music.artists.get("Harry Styles").is_none_or(|a| a.name == "Kali Uchis"));
    assert_eq!(h.app.music.artists.get("Kali Uchis").unwrap().count(), 3);
    h.app.lib.artist.show_rules = true;
    h.overflows();
    h.app.music.lib.conn.execute("DELETE FROM artist_rules", []).unwrap();
    for id in mine {
        h.app.music.lib.remove_track(id);
    }
}

#[test]
fn automatic_lists_are_on_home_above_jump_back_in() {
    let mut h = Harness::new();
    h.size = vec2(1440.0, 1800.0);
    // A mais antiga: os outros testes olham as do topo.
    let id = h.app.music.tracks.last().unwrap().id;
    h.app.music.lib.mark_played(id);
    h.app.go(Tab::Home);
    h.frame(vec![]);
    let (auto, back) = (h.find_exact("Automáticas"), h.find_exact("De volta ao som"));
    assert!(auto.y < back.y);
    let card = h.find_exact("Nunca ouvidas");
    h.click(card, PointerButton::Primary);
    assert_eq!((h.app.active_tab, h.app.lib.open_smart), (Tab::Playlists, Some(crate::music::smart::Smart::Unheard)));
}

#[test]
fn a_rule_playlist_is_made_on_screen() {
    let mut h = Harness::new();
    h.app.music.lib.conn.execute("DELETE FROM rule_playlists", []).unwrap();
    h.size = vec2(1280.0, 1000.0);
    h.app.go(Tab::Playlists);
    h.frame(vec![]);
    let at = h.find("Criar uma por regras");
    h.click(at, PointerButton::Primary);
    let r = h.app.lib.rule_edit.as_mut().unwrap();
    r.name = "Do dois".into();
    r.set.rules[0] = crate::music::rules::Rule {
        field: crate::music::rules::Field::Artist,
        op: crate::music::rules::Op::Contains,
        value: "Artista 2".into(),
    };
    for size in [vec2(700.0, 450.0), vec2(1280.0, 1000.0)] {
        h.size = size;
        h.overflows();
        assert!(h.find_exact("Salvar").y < size.y);
    }
    let at = h.find_exact("Salvar");
    h.click(at, PointerButton::Primary);
    let texts = h.frame(vec![]);
    assert!(h.app.lib.open_rule.is_some() && has(&texts, "Do dois") && has(&texts, "Faixa 2") && !has(&texts, "Faixa 3"));
    h.app.music.lib.conn.execute("DELETE FROM rule_playlists", []).unwrap();
}

#[test]
fn help_reopens_the_news() {
    let mut h = Harness::new();
    h.app.active_tab = crate::app::Tab::Help;
    h.frame(vec![]);
    let at = h.find("Ver as novidades desta versão");
    h.click(at, PointerButton::Primary);
    h.frame(vec![]);
    assert!(has(&h.frame(vec![]), "Novidades do Volumen"), "o botão da Ajuda reabre as novidades");
}

#[test]
fn repair_and_backup_dialogs_fit_and_ask_first() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = h.wav(dir.path(), "Dobrada", "Banda");
    let (b, path) = h.wav(dir.path(), "Dobrada (Official Video)", "Banda");
    super::repair_ui::open(&mut h.app, &h.ctx.clone());
    for _ in 0..100 {
        if has(&h.frame(vec![]), "Repetidas") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for size in [vec2(700.0, 450.0), vec2(1280.0, 800.0)] {
        h.size = size;
        h.overflows();
    }
    // A janela volta ao centro depois de mudar de tamanho.
    for _ in 0..4 {
        h.frame(vec![]);
    }
    let at = h.find("Juntar as repetidas (1)");
    h.click(at, PointerButton::Primary);
    assert!(std::path::Path::new(&path).exists(), "o primeiro clique só pergunta");
    assert!(has(&h.frame(vec![]), "Confirmar: 1 arquivos para a Lixeira"));
    let at = h.find_exact("Fechar");
    h.click(at, PointerButton::Primary);
    for id in [a, b] {
        h.app.music.lib.remove_track(id);
    }

    h.app.backup.confirm = Some((dir.path().join("x.zip"), crate::backup::Manifest { version: "2.6.0".into(), tracks: 3, ..Default::default() }));
    h.size = vec2(700.0, 450.0);
    h.overflows();
    assert!(has(&h.frame(vec![]), "Restaurar e reabrir"));
    let at = h.find_exact("Cancelar");
    h.click(at, PointerButton::Primary);
    assert!(h.app.backup.confirm.is_none());
}

#[test]
fn the_news_fit_and_lead_to_each_screen() {
    let mut h = Harness::new();
    super::news::open(&mut h.app);
    for size in [vec2(700.0, 450.0), vec2(1280.0, 900.0)] {
        h.size = size;
        for lang in [Lang::En, Lang::Pt] {
            h.app.config.lang = lang;
            h.overflows();
        }
        assert!(h.find("Conhecer a Lumen Connection").y < size.y);
    }
    assert!(!has(&h.frame(vec![]), "Pastas para organizar"));
    // Com mais de uma versão na lista, o botão fica depois da rolagem.
    h.size = vec2(1280.0, 1400.0);
    let scroll = |h: &mut Harness| {
        h.frame(vec![Event::PointerMoved(egui::pos2(640.0, 700.0))]);
        h.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -3000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..30 {
            h.frame(vec![]);
        }
    };
    scroll(&mut h);
    let at = h.find_exact("Ver tudo");
    h.click(at, PointerButton::Primary);
    scroll(&mut h);
    assert!(has(&h.frame(vec![]), "Pastas para organizar"));
    let at = h.find_exact("Começar a usar");
    h.click(at, PointerButton::Primary);
    assert!(!has(&h.frame(vec![]), "Experimentar"));
}

#[test]
fn the_mini_player_shows_the_song_and_its_controls_work() {
    let mut h = Harness::new();
    let ids: Vec<i64> = h.app.music.tracks.iter().take(4).map(|t| t.id).collect();
    h.app.music.play_all(ids.clone(), "Teste");
    h.app.config.queue_panel = false;
    // Sem o resto do app em volta: é outra janela.
    let draw = |h: &mut Harness, events: Vec<Event>| {
        h.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380.0, 124.0))),
            time: Some(h.time),
            events,
            ..Default::default()
        };
        let app = &mut h.app;
        let mut close = false;
        let out = h.ctx.run_ui(input, |ui| close = super::mini::content(app, ui));
        let mut texts = Vec::new();
        for s in &out.shapes {
            collect(&s.shape, s.clip_rect, &mut texts);
        }
        out.drop_without_applying_deltas();
        (texts, close)
    };
    draw(&mut h, vec![]);
    let (texts, _) = draw(&mut h, vec![]);
    let title = h.app.music.current().unwrap().title.clone();
    assert!(has(&texts, &title));
    for (t, r) in &texts {
        assert!(r.max.x <= 380.0 && r.max.y <= 124.0, "“{t}” sai do mini player");
    }
    let click = |h: &mut Harness, icon: &str| {
        let (texts, _) = draw(h, vec![]);
        let at = texts.iter().find(|t| t.0 == icon).unwrap_or_else(|| panic!("falta {icon}")).1.center();
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        draw(h, vec![Event::PointerMoved(at)]);
        draw(h, vec![press(true)]);
        draw(h, vec![press(false)]).1
    };
    click(&mut h, egui_phosphor::regular::SKIP_FORWARD);
    assert_eq!(h.app.music.queue.current, Some(ids[1]));
    assert!(click(&mut h, egui_phosphor::regular::X), "o X fecha só o mini player");
}

/// Mede de mentira todas as músicas.
fn measure_all(h: &mut Harness) {
    use crate::music::analysis::Sound;
    for (i, t) in h.app.music.tracks.clone().iter().enumerate() {
        let i = i as i64;
        let sound = Sound {
            bpm: 80.0 + i as f32 * 3.0,
            key: format!("{}A", 1 + i % 12),
            energy: 20 + i * 2 % 80,
            start_ms: 40,
            end_ms: 199_000,
            cutoff_hz: 20_000,
        };
        h.app.music.lib.set_sound(t.id, Some(&sound));
    }
    crate::music::library::bump();
    h.frame(vec![]);
}

#[test]
fn the_to_do_page_counts_what_is_missing_and_asks_before_going_online() {
    use crate::ui::care_ui::{Ask, Gap, lacking};
    let mut h = Harness::new();
    h.app.config.online_lyrics = false;
    h.app.config.online_info = false;
    crate::ui::care_ui::open(&mut h.app);
    for lang in [Lang::En, Lang::Pt] {
        h.app.config.lang = lang;
        for size in [vec2(700.0, 450.0), vec2(1280.0, 1100.0)] {
            h.size = size;
            h.overflows();
        }
    }
    h.app.music.lib.conn.execute("DELETE FROM track_facts", []).unwrap();
    crate::music::library::bump();
    h.frame(vec![]);
    let n = h.app.music.tracks.iter().filter(|t| !t.missing).count();
    assert_eq!(lacking(&h.app, Gap::Sound).len(), n);
    assert!(lacking(&h.app, Gap::Artist).len() < n);
    let texts = h.frame(vec![]);
    for s in ["Pendências da biblioteca", "Sem letra", "Buscar letras…", "Medir agora"] {
        assert!(has(&texts, s), "falta “{s}”");
    }
    let at = h.find("Buscar letras…");
    let texts = h.click(at, PointerButton::Primary);
    assert!(has(&texts, "Vai para o LRCLIB: nome da música, artista e duração."), "diz antes o que envia");
    let at = h.find_exact("Cancelar");
    h.click(at, PointerButton::Primary);
    assert!(!h.app.config.online_lyrics && h.app.music.jobs.lyrics.now().is_none(), "nada saiu");
    // Sem a chave, o reconhecimento pelo som não começa.
    let id = h.app.music.tracks[0].id;
    h.app.config.acoustid_key.clear();
    if crate::ui::care_ui::acoustid_key(&h.app).is_none() {
        h.app.lib.care.ask = Some((Ask::BySound, vec![id]));
        h.frame(vec![]);
        assert!(has(&h.frame(vec![]), "Falta a chave do AcoustID"));
        h.app.lib.care.ask = None;
    }
}

#[test]
fn what_was_found_online_is_checked_before_it_is_saved() {
    use crate::music::facts::Credit;
    use crate::music::jobs::Suggestion;
    use crate::music::online::Found;
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let (id, _) = h.wav(dir.path(), "Achada", "Alguém");
    let track = h.app.music.track(id).unwrap().clone();
    let found = Found {
        mbid: "x".into(),
        album: "Disco certo".into(),
        year: 1999,
        credits: vec![Credit { role: "producer".into(), name: "Produtora".into() }],
        sure: true,
        ..Default::default()
    };
    *h.app.music.jobs.suggestions.lock().unwrap() = vec![Suggestion { track, on: found.sure, found }];
    h.app.lib.care.review = true;
    h.size = vec2(700.0, 450.0);
    h.overflows();
    assert!(has(&h.frame(vec![]), "Álbum: Disco certo, Ano: 1999, 1 crédito"));
    let at = h.find("Gravar em 1");
    h.click(at, PointerButton::Primary);
    h.settle();
    let t = h.app.music.track(id).unwrap();
    assert_eq!((t.album.as_str(), t.year, t.title.as_str()), ("Disco certo", 1999, "Achada"));
    let (batch, _) = h.app.music.lib.last_undo().unwrap();
    super::song_sheet::open(&mut h.app, id);
    h.frame(vec![]);
    let texts = h.frame(vec![]);
    assert!(has(&texts, "Produção") && has(&texts, "Produtora"));
    h.overflows();
    h.app.lib.sheet = None;
    super::batch::undo(&mut h.app, batch);
    h.settle();
    assert_eq!(h.app.music.track(id).unwrap().album, "");
    h.app.music.lib.remove_track(id);
}

#[test]
fn moods_paths_and_sorting_use_the_measured_sound() {
    use crate::music::mix::{Mood, MoodSet};
    let mut h = Harness::new();
    // Sem medida, explica e oferece medir.
    h.app.music.lib.conn.execute("DELETE FROM track_facts", []).unwrap();
    crate::music::library::bump();
    h.frame(vec![]);
    h.app.lib.discover.mood = Some(MoodSet::of(Mood::Calm));
    h.frame(vec![]);
    assert!(has(&h.frame(vec![]), "Medir a biblioteca"));
    h.app.lib.discover.mood = None;
    measure_all(&mut h);
    h.app.lib.discover.mood = Some(MoodSet::of(Mood::Calm));
    h.size = vec2(700.0, 450.0);
    h.overflows();
    let at = h.find(&format!("{}  Tocar", egui_phosphor::regular::PLAY));
    h.click(at, PointerButton::Primary);
    assert_eq!(h.app.music.queue.context_name, "Rádio calma");
    assert!(h.app.music.queue.upcoming().len() > 20);

    let (from, to) = (h.app.music.tracks[0].id, h.app.music.tracks[25].id);
    let name = h.app.music.track(to).unwrap().title.clone();
    super::discover_ui::open_path(&mut h.app, from);
    h.overflows();
    let at = h.find("Chegar em qual música?");
    h.click(at, PointerButton::Primary);
    h.frame(vec![Event::Text(name.clone())]);
    h.frame(vec![]);
    let line = crate::ui::widgets::track_line(h.app.music.track(to).unwrap());
    let at = h.find_exact(&line);
    h.click(at, PointerButton::Primary);
    let at = h.find_exact("Salvar como playlist");
    h.click(at, PointerButton::Primary);
    let ids = h.app.lib.new_playlist.take().expect("pede o nome").1;
    assert_eq!((ids.first(), ids.last(), ids.len()), (Some(&from), Some(&to), 10));
    h.app.lib.discover.path = None;

    // Biblioteca pequena e toda medida: não pede para medir de novo.
    h.app.music.lib.conn.execute("UPDATE tracks SET missing = 1 WHERE id NOT IN (SELECT id FROM tracks LIMIT 4)", []).unwrap();
    crate::music::library::bump();
    h.frame(vec![]);
    h.app.lib.discover.mood = Some(MoodSet::of(Mood::Calm));
    h.frame(vec![]);
    assert!(!has(&h.frame(vec![]), "Medir a biblioteca"));
    h.app.lib.discover.mood = None;
    h.app.music.lib.conn.execute("UPDATE tracks SET missing = 0", []).unwrap();
    crate::music::library::bump();
}

#[test]
fn playlists_live_in_folders() {
    let mut h = Harness::new();
    h.size = vec2(1280.0, 2400.0);
    let id = h.app.music.lib.create_playlist("Guardada").unwrap();
    h.app.go(Tab::Playlists);
    h.frame(vec![]);
    let card = h.find_exact("Guardada");
    h.click(card, PointerButton::Secondary);
    let at = h.find("Mover para a pasta");
    h.click(at, PointerButton::Primary);
    let at = h.find("Nova pasta…");
    h.click(at, PointerButton::Primary);
    h.frame(vec![Event::Text("Festas".into())]);
    let at = h.find_exact("Criar");
    h.click(at, PointerButton::Primary);
    let folder = h.app.music.folders.iter().find(|f| f.name == "Festas").expect("criou").id;
    assert_eq!(h.app.music.playlist(id).unwrap().folder, folder);
    let at = h.find("Festas");
    let texts = h.click(at, PointerButton::Primary);
    assert!(!texts.iter().any(|(t, _)| t == "Guardada"), "fechada, esconde");
    h.app.music.lib.delete_folder(folder);
    h.frame(vec![]);
    assert!(h.frame(vec![]).iter().any(|(t, _)| t == "Guardada"), "sem a pasta, volta para fora");
    h.app.music.lib.delete_playlist(id);
}

#[test]
fn lyrics_are_translated_searched_and_turned_into_a_card() {
    let mut h = Harness::new();
    let id = h.app.music.tracks[3].id;
    h.app.music.lib.keep_net_lyrics(id, Some("[00:01.00]Primeira linha cantada\n[00:05.00]Segunda linha cantada"));
    h.app.music.lib.set_translation(id, "First line\nSecond line");
    h.app.music.play_all(vec![id], "t");
    h.app.music.pause();
    h.app.config.queue_panel = true;
    h.app.player_ui.lyrics_tab = true;
    let mut texts = vec![];
    for _ in 0..100 {
        texts = h.frame(vec![]);
        if has(&texts, "Second line") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(has(&texts, "Segunda linha cantada") && has(&texts, "Second line"));
    let mut hit = None;
    for _ in 0..100 {
        hit = crate::ui::command::search(&h.app, "segunda linha").into_iter().find(|x| x.group == crate::ui::command::Group::Lyrics);
        if hit.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.frame(vec![]);
    }
    assert_eq!(hit.expect("acha pela letra").title, "“Segunda linha cantada”");
    for size in [vec2(1280.0, 800.0), vec2(700.0, 450.0)] {
        h.size = size;
        super::lyrics_ui::open_card(&mut h.app, None);
        h.overflows();
        assert!(has(&h.frame(vec![]), "Salvar imagem"));
        super::lyrics_ui::open_translation(&mut h.app);
        h.app.lib.lyrics.card = None;
        h.overflows();
        h.app.lib.lyrics.translate = None;
    }
    h.app.config.queue_panel = false;
    h.app.player_ui.lyrics_tab = false;
}

#[test]
fn the_phone_can_drive_what_plays_here() {
    use crate::sync::remote::{Cmd, run, state};
    let mut h = Harness::new();
    let ids: Vec<i64> = h.app.music.tracks.iter().take(4).map(|t| t.id).collect();
    h.app.music.queue.set_shuffle(false);
    h.app.music.play_all(ids.clone(), "Lista");
    h.app.music.pause();
    h.app.music.queue.user.clear();
    run(&mut h.app, Cmd::Next);
    run(&mut h.app, Cmd::Enqueue(ids[0]));
    run(&mut h.app, Cmd::Volume(0.5));
    let s = state(&h.app);
    assert_eq!((s["current"]["trackId"].as_i64(), s["contextName"].as_str()), (Some(ids[1]), Some("Lista")));
    assert_eq!((s["next"][0]["trackId"].as_i64(), s["next"][1]["trackId"].as_i64()), (Some(ids[0]), Some(ids[2])));
    assert_eq!(s["volume"].as_f64(), Some(0.5));
    assert!(!s.to_string().contains("/nada/"), "caminhos não saem daqui");
    run(&mut h.app, Cmd::Jump(1));
    assert_eq!(h.app.music.queue.current, Some(ids[2]));
    run(&mut h.app, Cmd::Play(-1, None));
    assert_eq!(h.app.music.queue.current, Some(ids[2]), "música que não existe não muda nada");
}

/// O ícone fica no centro do botão, e os vizinhos na mesma linha, com o coração
/// cheio (outra fonte) ou vazio.
#[test]
fn icons_sit_in_the_middle_and_share_a_line() {
    use egui_phosphor::regular as ic;
    let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() <= 1.0, "{what}: {a} e {b}");
    let mut h = Harness::new();
    let dir = std::env::temp_dir().join("lumen-icones");
    std::fs::create_dir_all(&dir).unwrap();
    let (id, _) = h.wav(&dir, "Ícones no lugar", "Alguém");
    h.app.music.play(id, vec![id], "Teste");
    h.app.go(Tab::Home);

    // A lupa e o "Início" do menu: a linha da marca tem 32 e começa a 14 do alto.
    h.frame(vec![]);
    let lens = h.find_exact(ic::MAGNIFYING_GLASS);
    near(lens.y, 14.0 + 16.0, "a lupa na linha da marca");

    for liked in [false, true] {
        if h.app.music.current().unwrap().liked != liked {
            h.app.music.toggle_like(id);
        }
        // No cartão do início: mesma linha e vãos iguais.
        h.app.player_ui.fullscreen = false;
        h.frame(vec![]);
        let all = h.frame(vec![]);
        let hero = |icon: &str| all.iter().filter(|(t, r)| t == icon && r.min.x > 230.0 && r.max.y < 420.0).map(|x| x.1).next().unwrap();
        let (heart, pencil, full) = (hero(ic::HEART), hero(ic::PENCIL_SIMPLE), hero(ic::ARROWS_OUT_SIMPLE));
        near(heart.center().y, pencil.center().y, "coração e lápis no início");
        near(full.center().y, pencil.center().y, "tela cheia e lápis no início");
        near(pencil.center().x - heart.center().x, full.center().x - pencil.center().x, "vãos do início");

        h.app.player_ui.fullscreen = true;
        h.frame(vec![]);
        let (heart, pencil) = (h.find_exact(ic::HEART), h.find_exact(ic::PENCIL_SIMPLE));
        near(heart.y, pencil.y, "coração e lápis na tela cheia");
        let back = h.find_exact(ic::SKIP_BACK);
        let all = h.frame(vec![]);
        let play = all.iter().find(|(t, _)| t == ic::PAUSE || t == ic::PLAY).unwrap().1.center();
        near(play.y, back.y, "tocar e anterior");
        // Os cinco botões ficam no meio da capa, como o título e a barra.
        let next = h.find_exact(ic::SKIP_FORWARD);
        let cover = 40.0 + (h.size.x - 80.0 - 48.0) * 0.54 / 2.0;
        near((back.x + next.x) / 2.0, cover, "botões no meio da capa");

        // Arrastando a barra, o tempo aparece acima dela; ao soltar, some.
        let clocks = |all: &[(String, Rect)]| -> Vec<Rect> {
            all.iter().filter(|(t, _)| t.split_once(':').is_some_and(|(m, s)| m.parse::<u32>().is_ok() && s.len() == 2)).map(|x| x.1).collect()
        };
        let all = h.frame(vec![]);
        let row: Vec<Rect> = clocks(&all).into_iter().filter(|r| r.center().x < h.size.x * 0.6).collect();
        let (start, end) = (row[0], *row.last().unwrap());
        let at = egui::pos2((start.max.x + end.min.x) / 2.0, start.center().y);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![press(true)]);
        let held = h.frame(vec![Event::PointerMoved(at + vec2(6.0, 0.0))]);
        let above = |all: &[(String, Rect)]| clocks(all).iter().any(|r| r.max.y < at.y - 8.0 && (r.center().x - at.x).abs() < 30.0);
        assert!(above(&held), "o tempo sob o dedo");
        h.frame(vec![press(false)]);
        assert!(!above(&h.frame(vec![])), "some ao soltar");
    }
    // O triângulo de tocar é deslocado de propósito na grade; o de pausar, não.
    let mid = egui::pos2(100.0, 100.0);
    let out = h.ctx.run_ui(RawInput::default(), |ui| {
        let font = egui::FontId::new(26.0, crate::ui::theme::fill_family());
        crate::ui::theme::paint_icon(ui.painter(), mid, ic::PAUSE, font, egui::Color32::WHITE);
    });
    let mut texts = Vec::new();
    out.shapes.iter().for_each(|s| collect(&s.shape, s.clip_rect, &mut texts));
    out.drop_without_applying_deltas();
    let pause = texts.iter().find(|(t, _)| t == ic::PAUSE).unwrap().1.center();
    near(pause.x, mid.x, "pausar, de lado");
    near(pause.y, mid.y, "pausar, na altura");
    h.app.music.lib.remove_track(id);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_album_page_keeps_its_name_in_sight_and_confirms_on_the_button() {
    use egui_phosphor::regular as ic;
    let mut h = Harness::new();
    // Lista comprida o bastante para o cabeçalho sair da tela.
    let mut extra = Vec::new();
    for i in 0..60 {
        let new = NewTrack { title: format!("Outra {i}"), album: "AA Disco".into(), path: format!("/nada/outra-{i}.mp3"), duration_ms: 1000, ..Default::default() };
        extra.push(h.app.music.lib.add_track(&new).unwrap().0);
    }
    let album = "AA Disco";
    h.size = vec2(1280.0, 800.0);
    h.app.go(Tab::Songs);
    h.app.lib.view = crate::ui::library_tab::View::Albums;
    h.frame(vec![]);
    let card = h.find_exact(album);
    h.click(card, PointerButton::Primary);
    assert!(h.app.lib.group.is_some(), "abre o álbum");
    // O nome fica acima da lista.
    let all = h.frame(vec![]);
    let name = all.iter().find(|(t, _)| t == album).expect("nome do álbum").1.center();
    let first = h.find("Outra ");
    assert!(name.y < first.y);

    let before = h.app.toasts.len();
    let queue = h.frame(vec![]).iter().filter(|(t, r)| t == ic::QUEUE && r.min.y < first.y).map(|x| x.1.center()).next().unwrap();
    let after = h.click(queue, PointerButton::Primary);
    assert!(after.iter().any(|(t, r)| t == ic::CHECK && r.contains(queue)), "o botão confirma");
    assert_eq!(h.app.toasts.len(), before, "sem aviso solto");

    for size in [vec2(1280.0, 480.0), vec2(700.0, 450.0)] {
        h.size = size;
        h.overflows();
        h.frame(vec![Event::PointerMoved(egui::pos2(size.x / 2.0, 300.0))]);
        h.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -3000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..30 {
            h.frame(vec![]);
        }
        let held = h.find_exact(album);
        assert!(held.y < 120.0, "o nome fica preso no alto: {held:?}");
        h.overflows();
    }
    // Os testes dividem a biblioteca.
    extra.into_iter().for_each(|id| h.app.music.lib.remove_track(id));
}
