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
}

impl Harness {
    fn new() -> Self {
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
                })
                .unwrap();
        }
        let mut h = Harness { ctx, app, size: vec2(1280.0, 800.0), time: 0.0, commands: vec![], _rt: rt };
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
            for s in [Section::Look, Section::Library, Section::Downloads, Section::System] {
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
    let at = h.find("Criar");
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
    h.frame(vec![]);
    assert!(has(&h.frame(vec![]), "Tirar capa"));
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
