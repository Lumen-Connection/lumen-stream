//! Novidades de cada versão: aparecem uma vez depois de atualizar, por qualquer
//! caminho, e reabrem pela Ajuda. O mesmo texto vai para o release do GitHub
//! (`docs/novidades`).

use egui::{RichText, Ui, vec2};
use egui_phosphor::regular as ic;

use crate::app::{App, Tab};
use crate::config::settings::Config;
use crate::ui::i18n::Lang;
use crate::ui::settings_tab::Section;
use crate::ui::theme;
use crate::ui::widgets::tr;

pub const SITE: &str = "https://lumenconnection.com.br/";

#[derive(Clone, Copy)]
enum Try {
    Search,
    Songs,
    Playlists,
    Mini,
    Recap,
    Care,
    Settings(Section),
}

struct Item {
    icon: &'static str,
    title: (&'static str, &'static str),
    text: (&'static str, &'static str),
    /// Leva à tela da novidade.
    go: Option<Try>,
}

struct Release {
    version: &'static str,
    /// Os destaques, com ícone.
    main: &'static [Item],
    /// O resto, em "Ver tudo".
    more: &'static [(&'static str, &'static str)],
}

/// Da mais nova para a mais antiga.
const RELEASES: &[Release] = &[
    Release {
        version: "2.7.3",
        main: &[
            Item {
                icon: ic::IMAGE,
                title: ("A capa manda na tela", "The cover sets the scene"),
                text: (
                    "Playlists, álbuns e artistas abrem com a capa grande, que se dissolve no fundo, e as cores da página saem dela. Dá para desligar em Configurações, Aparência.",
                    "Playlists, albums and artists open with a large cover that melts into the background, and the page takes its colours from it. You can turn this off in Settings, Appearance.",
                ),
                go: Some(Try::Playlists),
            },
            Item {
                icon: ic::MUSIC_NOTES,
                title: ("Player com mais resposta", "A player that responds"),
                text: (
                    "O tempo aparece sobre a barra enquanto você arrasta, a capa recolhe na pausa e a letra destaca o verso atual.",
                    "The time shows above the bar while you drag, the cover pulls back when paused, and lyrics highlight the current line.",
                ),
                go: None,
            },
            Item {
                icon: ic::CHECK,
                title: ("Menos avisos", "Fewer notices"),
                text: (
                    "A confirmação aparece no próprio botão. Os avisos ficam para erros, tarefas longas e o que dá para desfazer.",
                    "Buttons confirm the action themselves. Notices are kept for errors, long tasks and things you can undo.",
                ),
                go: None,
            },
            Item {
                icon: ic::WARNING_CIRCLE,
                title: ("Erros que ajudam", "Errors that help"),
                text: (
                    "As mensagens dizem o que aconteceu e o que fazer. Na fila, um download que falhou tem o botão Tentar de novo.",
                    "Messages say what happened and what to do. In the queue, a failed download has a Try again button.",
                ),
                go: None,
            },
        ],
        more: &[
            ("Gênero e ano aparecem nas páginas quando a biblioteca tem essa informação.", "Genre and year show on pages when the library has them."),
            ("O nome e o botão Tocar ficam no alto enquanto você rola a lista.", "The name and the Play button stay at the top as you scroll."),
            ("Sem internet, a fila volta a tentar sozinha.", "When offline, the queue tries again by itself."),
        ],
    },
    Release {
        version: "2.7.2",
        main: &[
            Item {
                icon: ic::CURSOR_CLICK,
                title: ("Um destaque por tela", "One highlight per screen"),
                text: (
                    "A cor do tema fica na ação principal. Abas, filtros e itens do menu escolhidos usam um tom neutro.",
                    "The theme colour is kept for the main action. Selected tabs, filters and menu items use a neutral tone.",
                ),
                go: None,
            },
            Item {
                icon: ic::BROOM,
                title: ("Menos linhas e cores", "Fewer lines and colours"),
                text: (
                    "Cartões sem contorno, histórico sem caixa dentro de caixa e capas de reserva em cor chapada, sem degradê.",
                    "Cards without outlines, a history without boxes inside boxes, and flat placeholder covers with no gradient.",
                ),
                go: None,
            },
            Item {
                icon: ic::MUSIC_NOTES,
                title: ("Tudo na mesma linha", "Everything in line"),
                text: (
                    "O filtro da biblioteca se ajusta para os ícones caberem ao lado, e as opções da fila começam no mesmo ponto.",
                    "The library filter shrinks so the icons fit beside it, and queue options start at the same point.",
                ),
                go: None,
            },
            Item {
                icon: ic::CHECK_SQUARE,
                title: ("Os mesmos controles em todo o app", "The same controls everywhere"),
                text: (
                    "Caixas de seleção, estrelas e botões de ícone têm um só desenho. Os botões da fila agora dizem o que fazem.",
                    "Checkboxes, stars and icon buttons share one design. Queue buttons now say what they do.",
                ),
                go: None,
            },
            Item {
                icon: ic::ARTICLE,
                title: ("Textos mais curtos", "Shorter text"),
                text: (
                    "Saíram rótulos repetidos e termos técnicos. \"Limpar temporários\" fica só em Configurações, Sistema, e no Ctrl+K.",
                    "Repeated labels and technical terms are gone. \"Clear temp files\" is now only in Settings, System, and in Ctrl+K.",
                ),
                go: None,
            },
        ],
        more: &[],
    },
    Release {
        version: "2.7.1",
        main: &[
            Item {
                icon: ic::HEART,
                title: ("Ícones no lugar", "Icons where they belong"),
                text: (
                    "Tocar, pausar e curtir ficam no centro do botão e na mesma linha dos vizinhos, também quando estão ativos.",
                    "Play, pause and like sit in the middle of their buttons and in line with the ones beside them, even when active.",
                ),
                go: None,
            },
            Item {
                icon: ic::HOUSE,
                title: ("Cartão do início com margens iguais", "Even margins on the home card"),
                text: (
                    "O texto fica à mesma distância de todas as bordas, e os botões têm o mesmo espaço entre si.",
                    "The text keeps the same distance from every edge, and the buttons are evenly spaced.",
                ),
                go: None,
            },
            Item {
                icon: ic::MAGNIFYING_GLASS,
                title: ("Busca alinhada à marca", "Search in line with the logo"),
                text: (
                    "A lupa do menu lateral fica na mesma altura do nome do app.",
                    "The magnifying glass in the side menu is level with the app name.",
                ),
                go: None,
            },
            Item {
                icon: ic::CURSOR_CLICK,
                title: ("Clique em qualquer ponto", "Click anywhere"),
                text: (
                    "Downloads recentes, retrospectiva, jogos e músicas para transcrever abrem pela linha ou pelo cartão inteiro.",
                    "Recent downloads, the recap, games and songs to transcribe open from the whole row or card.",
                ),
                go: None,
            },
            Item {
                icon: ic::BROOM,
                title: ("Telas mais limpas", "Cleaner screens"),
                text: (
                    "Saíram os textos repetidos e os termos técnicos. O link copiado aparece abaixo do campo, sem empurrar os botões.",
                    "Repeated text and technical terms are gone. A copied link shows below the field, without pushing the buttons.",
                ),
                go: None,
            },
        ],
        more: &[],
    },
    Release {
        version: "2.7.0",
        main: &[
            Item {
                icon: ic::MICROPHONE_STAGE,
                title: ("Letras que acompanham a música", "Lyrics that follow the song"),
                text: (
                    "Na tela cheia, a letra fica ao lado da capa. Busque a que falta, cole a tradução e salve um trecho como imagem.",
                    "In full screen, lyrics sit beside the cover. Find missing ones, paste a translation and save a line as a picture.",
                ),
                go: Some(Try::Songs),
            },
            Item {
                icon: ic::SMILEY,
                title: ("Rádio por humor e caminhos", "Mood radio and paths"),
                text: (
                    "O app mede ritmo, tom e energia das suas músicas para tocar conforme o momento, ou ir de uma música a outra aos poucos.",
                    "The app measures the tempo, key and energy of your songs to match the moment, or to move from one song to another little by little.",
                ),
                go: Some(Try::Playlists),
            },
            Item {
                icon: ic::CALENDAR_STAR,
                title: ("Sua semana e máquina do tempo", "Your week and time machine"),
                text: (
                    "Toda segunda, uma lista nova. E na retrospectiva, volte a um mês e ouça o que mais tocava, ou salve o cartaz de festival.",
                    "A new list every Monday. And in the recap, go back to a month and hear what you played most, or save the festival poster.",
                ),
                go: Some(Try::Recap),
            },
            Item {
                icon: ic::CHECK_SQUARE,
                title: ("Pendências da biblioteca", "Library to-dos"),
                text: (
                    "Veja o que falta e complete capas, álbum, ano, gênero e créditos. Você confere antes, e dá para desfazer.",
                    "See what is missing and fill in covers, album, year, genre and credits. You check first, and can undo it.",
                ),
                go: Some(Try::Care),
            },
            Item {
                icon: ic::DEVICE_MOBILE,
                title: ("Controle pelo celular", "Control from your phone"),
                text: (
                    "Com o Volumen 2.7 no celular, toque, pause e troque a música daqui, pela rede de casa. Ligue em Configurações.",
                    "With Volumen 2.7 on your phone, play, pause and change the music here over your home network. Turn it on in Settings.",
                ),
                go: Some(Try::Settings(Section::Library)),
            },
        ],
        more: &[
            ("Abertura nova, com o progresso de verdade do que está sendo baixado.", "New opening screen, with real progress for what is being downloaded."),
            ("Transição sem silêncios entre as músicas.", "Transitions that skip the silence between songs."),
            ("Ordenar playlists por ritmo e tom.", "Sort playlists by tempo and key."),
            ("Pastas para organizar as playlists.", "Folders to organise your playlists."),
            ("Busca por um trecho da letra, no Ctrl+K.", "Search by a line from the lyrics, with Ctrl+K."),
            ("Ficha da música: créditos, ritmo, tom e qualidade real do arquivo.", "Song details: credits, tempo, key and the file's real quality."),
            ("Identificar músicas pelo som, com uma chave gratuita do AcoustID.", "Identify songs by sound, with a free AcoustID key."),
            ("O aleatório evita o que tocou há pouco e separa músicas do mesmo artista.", "Shuffle avoids what just played and keeps songs by the same artist apart."),
            ("O celular recebe letras, créditos e o som medido ao sincronizar.", "Your phone gets lyrics, credits and the measured sound when it syncs."),
        ],
    },
    Release {
        version: "2.6.0",
        main: &[
            Item {
                icon: ic::MICROPHONE_STAGE,
                title: ("Busca com capas e perfil de artista", "Search with covers, and artist profiles"),
                text: (
                    "Ctrl+K mostra a capa de cada música. Clique num artista para ver tudo dele: mais tocadas, álbuns e participações.",
                    "Ctrl+K shows each song's cover. Click an artist to see everything they have: most played, albums and features.",
                ),
                go: Some(Try::Search),
            },
            Item {
                icon: ic::PENCIL_SIMPLE,
                title: ("Edite de qualquer lugar", "Edit from anywhere"),
                text: (
                    "Botão direito na capa ou no título, na barra, na tela cheia e na fila. Selecione várias para editar juntas, com desfazer.",
                    "Right-click the cover or title in the bar, full screen or queue. Select several to edit them together, with undo.",
                ),
                go: Some(Try::Songs),
            },
            Item {
                icon: ic::PICTURE_IN_PICTURE,
                title: ("Mini player", "Mini player"),
                text: (
                    "Uma janela pequena, sempre por cima, com capa, controles e a letra. Abra com Ctrl+M durante uma música.",
                    "A small always-on-top window with the cover, controls and lyrics. Press Ctrl+M while a song plays.",
                ),
                go: Some(Try::Mini),
            },
            Item {
                icon: ic::FUNNEL,
                title: ("Playlists que se atualizam", "Playlists that update themselves"),
                text: (
                    "Crie playlists por regras, como gênero e ano, ou acompanhe um link do Spotify ou do YouTube e baixe só o que é novo.",
                    "Build playlists from rules such as genre and year, or follow a Spotify or YouTube link and download only what's new.",
                ),
                go: Some(Try::Playlists),
            },
            Item {
                icon: ic::ARCHIVE,
                title: ("Backup e restauração", "Backup and restore"),
                text: (
                    "Biblioteca, playlists, histórico e configurações num arquivo só, para trocar de computador sem perder nada.",
                    "Library, playlists, history and settings in a single file, so you can switch computers without losing them.",
                ),
                go: Some(Try::Settings(Section::System)),
            },
        ],
        more: &[
            ("Rádio da música: toca as parecidas da sua biblioteca.", "Song radio: plays similar songs from your library."),
            ("As listas automáticas também aparecem no Início.", "Automatic lists are on Home too."),
            ("Limpeza de títulos, com prévia do antes e depois.", "Title clean-up, with a before and after preview."),
            ("Encontra arquivos que mudaram de pasta e junta músicas repetidas.", "Finds files that moved and merges duplicate songs."),
            ("Abre e exporta playlists .m3u8.", "Opens and exports .m3u8 playlists."),
            ("Álbuns na ordem das faixas, separados por artista.", "Albums in track order, kept apart by artist."),
            ("Artistas separados quando a música tem mais de um, com correção de um clique.", "Artists are split when a song has more than one, with one-click fixes."),
            ("Continuar tocando na bandeja ao fechar a janela (em Configurações, Sistema).", "Keep playing in the tray when the window closes (Settings, System)."),
            ("Escolha da saída de som (em Configurações, Som).", "Choose the audio output (Settings, Sound)."),
            ("Timer para parar no fim da música.", "Sleep timer that stops after the current song."),
            ("Corrigido: músicas que apareciam com duração zero.", "Fixed: songs that showed a zero length."),
        ],
    },
];

#[derive(Default)]
pub struct NewsUi {
    /// Versões na tela, por índice em `RELEASES`.
    shown: Vec<usize>,
    all: bool,
}

fn parse(v: &str) -> semver::Version {
    // Antes da 2.6.0 a versão vista não era guardada.
    semver::Version::parse(v).unwrap_or(semver::Version::new(2, 5, 0))
}

/// O que saiu depois da versão vista, da mais nova para a mais antiga.
fn since(seen: &str, now: &str) -> Vec<usize> {
    let (seen, now) = (parse(seen), parse(now));
    let new = |r: &Release| parse(r.version) > seen && parse(r.version) <= now;
    (0..RELEASES.len()).filter(|i| new(&RELEASES[*i])).collect()
}

/// Decide, ao abrir, se há novidade para mostrar. Quem acabou de instalar não vê:
/// para essa pessoa tudo é novo.
pub fn at_start(config: &mut Config) -> NewsUi {
    let now = env!("CARGO_PKG_VERSION");
    if config.seen_version == now {
        return NewsUi::default();
    }
    let shown = if config.onboarded { since(&config.seen_version, now) } else { Vec::new() };
    config.seen_version = now.to_string();
    config.save();
    NewsUi { shown, all: false }
}

/// Uma versão de ajustes vem junto da que ela ajusta: sozinha, esconderia os recursos novos.
pub fn open(app: &mut App) {
    let line = |r: &Release| r.version.rsplit_once('.').map(|v| v.0);
    let shown = (0..RELEASES.len()).filter(|i| line(&RELEASES[*i]) == line(&RELEASES[0])).collect();
    app.news = NewsUi { shown, all: false };
}

enum Act {
    Close,
    Site,
    Try(Try),
}

pub fn render(app: &mut App, ctx: &egui::Context) {
    if app.news.shown.is_empty() {
        return;
    }
    let p = app.config.lang == Lang::Pt;
    let shown = app.news.shown.clone();
    let mut all = app.news.all;
    let height = (ctx.content_rect().height() - 240.0).clamp(120.0, 680.0);
    let (act, close) = crate::ui::library_tab::dialog(ctx, "novidades", 600.0, |ui| {
        let version = RELEASES[shown[0]].version.trim_end_matches(".0");
        let title = if p { format!("Novidades do {} {version}", brand!()) } else { format!("What's new in {} {version}", brand!()) };
        ui.label(theme::title(title, 21.0));
        ui.add_space(4.0);
        let mut act = None;
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (n, i) in shown.iter().enumerate() {
                let r = &RELEASES[*i];
                if n > 0 {
                    ui.add_space(14.0);
                    let v = r.version;
                    theme::section_label(ui, &if p { format!("Versão {v}") } else { format!("Version {v}") });
                }
                for item in r.main {
                    if let Some(t) = row(ui, item, p) {
                        act = Some(Act::Try(t));
                    }
                }
                if all {
                    ui.add_space(6.0);
                    for (pt, en) in r.more {
                        let text = RichText::new(format!("•  {}", tr(p, pt, en))).color(theme::text_muted());
                        ui.add(egui::Label::new(text).wrap());
                    }
                }
            }
            ui.add_space(8.0);
            if !all && shown.iter().any(|i| !RELEASES[*i].more.is_empty()) && ui.add(theme::ghost_button(tr(p, "Ver tudo", "See everything"))).clicked() {
                all = true;
            }
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            let site = format!("{}  {}", tr(p, "Conhecer a Lumen Connection", "Discover Lumen Connection"), ic::ARROW_UP_RIGHT);
            if ui.add(theme::accent_button(&site)).on_hover_text(SITE).clicked() {
                act = Some(Act::Site);
            }
            if ui.add(theme::ghost_button(tr(p, "Começar a usar", "Start using it"))).clicked() {
                act = Some(Act::Close);
            }
        });
        act
    });
    app.news.all = all;
    match act.or(close.then_some(Act::Close)) {
        Some(Act::Close) => app.news.shown.clear(),
        // A janela fica: quem foi ao site ainda não leu o resto.
        Some(Act::Site) => {
            open::that(SITE).ok();
        }
        Some(Act::Try(t)) => {
            app.news.shown.clear();
            go(app, t);
        }
        None => {}
    }
}

fn row(ui: &mut Ui, item: &Item, p: bool) -> Option<Try> {
    let mut out = None;
    ui.add_space(10.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 10, theme::accent_soft());
        theme::paint_icon(ui.painter(), r.center(), item.icon, egui::FontId::proportional(18.0), theme::accent_text());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let title = RichText::new(tr(p, item.title.0, item.title.1)).font(theme::bold_id(14.0));
            ui.add(egui::Label::new(title).wrap());
            let text = RichText::new(tr(p, item.text.0, item.text.1)).size(13.0).color(theme::text_muted());
            ui.add(egui::Label::new(text).wrap());
            if let Some(t) = item.go {
                let label = RichText::new(tr(p, "Experimentar", "Try it")).size(13.0).color(theme::accent_text());
                if ui.add(egui::Button::new(label).frame(false)).clicked() {
                    out = Some(t);
                }
            }
        });
    });
    out
}

fn go(app: &mut App, t: Try) {
    match t {
        Try::Search => app.cmd_palette_open = true,
        Try::Songs => app.go(Tab::Songs),
        Try::Playlists => app.go(Tab::Playlists),
        Try::Mini if app.music.current().is_some() => app.mini = true,
        Try::Mini => app.go(Tab::Songs),
        Try::Recap => app.go(Tab::Recap),
        Try::Care => crate::ui::care_ui::open(app),
        Try::Settings(s) => {
            app.go(Tab::Settings);
            app.settings_section = s;
        }
    }
}

/// O texto do release no GitHub, em português e inglês.
#[cfg(test)]
fn markdown(r: &Release) -> String {
    let side = |p: bool| {
        let mut s = String::new();
        for i in r.main {
            s += &format!("- **{}**: {}\n", tr(p, i.title.0, i.title.1), tr(p, i.text.0, i.text.1));
        }
        for (pt, en) in r.more {
            s += &format!("- {}\n", tr(p, pt, en));
        }
        s
    };
    format!("## Novidades\n\n{}\n## What's new\n\n{}\n[Lumen Connection]({SITE})\n", side(true), side(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_news_and_the_release_text_matches() {
        let now = env!("CARGO_PKG_VERSION");
        assert_eq!(RELEASES[0].version, now, "escreva as novidades da {now} em ui/news.rs");
        assert!((3..=5).contains(&RELEASES[0].main.len()));
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("docs/novidades/v{now}.md"));
        let want = markdown(&RELEASES[0]);
        if std::env::var("ESCREVER_NOVIDADES").is_ok() {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &want).unwrap();
        }
        let have = std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(have, want, "rode o teste com ESCREVER_NOVIDADES=1 para atualizar {}", file.display());
    }

    #[test]
    fn news_show_once_after_an_update_and_never_on_a_new_install() {
        assert_eq!(since("", "2.6.0"), [4], "quem vem da 2.5, que não guardava a versão vista");
        assert_eq!(since("2.5.0", "2.7.0"), [3, 4], "pulou uma versão");
        assert_eq!(since("2.6.0", "2.6.0"), Vec::<usize>::new());
        assert_eq!(since("2.5.0", "2.5.9"), Vec::<usize>::new(), "nada do futuro");
        let mut c = Config { onboarded: true, seen_version: "2.6.0".into(), ..Default::default() };
        assert_eq!(at_start(&mut c).shown, [0, 1, 2, 3]);
        assert!(at_start(&mut c).shown.is_empty(), "uma vez só");
        let mut c = Config { onboarded: false, ..Default::default() };
        assert!(at_start(&mut c).shown.is_empty(), "instalação nova");
    }
}
