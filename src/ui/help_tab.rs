use crate::app::App;
use crate::ui::i18n::Lang;
use crate::ui::theme;

pub fn render(app: &mut App, _ctx: &egui::Context, ui: &mut egui::Ui) {
    let s = crate::ui::i18n::s(app.config.lang);
    let pt = app.config.lang == Lang::Pt;

    theme::page_header(
        ui,
        s.nav_help,
        if pt {
            "Perguntas frequentes, atalhos e ferramentas de suporte."
        } else {
            "FAQ, shortcuts and support tools."
        },
    );
    ui.add_space(20.0);
    let news = if pt { "Ver as novidades desta versão" } else { "See what's new in this version" };
    if ui.add(theme::ghost_button(news)).clicked() {
        crate::ui::news::open(app);
    }
    ui.add_space(12.0);

    let faq: &[(&str, &str)] = if pt {
        &[
            ("Como baixar um vídeo ou música?",
             "Cole o link na aba Baixar Vídeo/Música e clique em Download. Você pode ajustar nome, pasta, formato e qualidade antes de confirmar."),
            ("O download falhou. O que fazer?",
             "Em Configurações → Sistema, clique em \"Atualizar yt-dlp\" (o YouTube muda com frequência). Veja também o \"Modo de diagnóstico\" e o log."),
            ("Como baixar de uma playlist?",
             "Cole o link da playlist na Fila de downloads e escolha o tipo (Música/Vídeo). A fila expande em todos os itens."),
            ("Como transcrever um vídeo?",
             "No Converter dá para transcrever a música que está tocando, uma da biblioteca ou um arquivo do computador. Para um link, use as abas Vídeo/Música. Na 1ª vez o Whisper é baixado (~150 MB)."),
            ("Onde ficam os arquivos?",
             "Na pasta de download padrão (defina em Configurações ou na aba Pastas). Cada item do histórico tem \"abrir arquivo/pasta\"."),
            ("Como pôr minhas músicas na biblioteca?",
             "Em Músicas, clique em Adicionar pasta ou arraste os arquivos para a janela. O que você baixar como música entra sozinho."),
            ("Cadê o Lumen Stream?",
             concat!("É este app. O nome, o símbolo e as cores mudaram para ", brand!(), ". Seus arquivos, histórico e configurações continuam iguais, no mesmo lugar.")),
            ("Eu usava o Lumen Music. Perdi algo?",
             concat!("Não. Na primeira abertura o ", brand!(), " copia músicas, playlists, curtidas e celulares pareados. Os dados do Lumen Music continuam onde estavam.")),
            ("Como levar as músicas para o celular?",
             "Em Configurações → Música e celular, ligue a sincronização e clique em Parear um celular. Os dois precisam estar na mesma rede Wi-Fi."),
            ("Por que só algumas playlists aparecem na lateral?",
             "A lateral mostra só as que você fixou. Para fixar ou tirar, clique com o botão direito na playlist (ou no “…” dentro dela) e escolha Fixar na barra lateral. Todas continuam em Playlists."),
            ("Como mudar o nome ou a capa de uma música?",
             "Clique com o botão direito na capa ou no nome da música, em qualquer lista, na barra do player, na tela cheia ou na fila, e escolha Editar música e capa. O lápis faz o mesmo. Ao trocar a capa, arraste e aproxime a imagem para enquadrar como quiser. As mudanças vão para o próprio arquivo; se o formato não aceitar etiquetas, mudam só no app."),
            ("O que são as playlists automáticas?",
             "Em Playlists há quatro listas que o app monta sozinho: mais tocadas, adicionadas há pouco, curtidas que você não ouve há 30 dias e nunca ouvidas. Elas ficam só neste computador. Em Criar uma por regras você monta a sua, por gênero, ano, artista e outros."),
            ("Um artista aparece dividido ou junto com outro. Como arrumo?",
             "Abra o artista e use o menu “…”: É um artista só, Separar artistas, Juntar com outro artista ou Não é artista. Dá para desfazer, e o texto dentro do arquivo não muda."),
            ("Como edito várias músicas de uma vez?",
             "Selecione as músicas na lista e escolha Editar. Só muda o que você preencher, e dá para desfazer. Limpar títulos mostra antes como cada nome ficaria."),
            ("Como levo tudo para outro computador?",
             "Em Configurações → Sistema, crie um backup e restaure no outro computador. Ele guarda biblioteca, playlists, histórico, capas e configurações; os arquivos de música você copia à parte."),
            ("Como acompanho uma playlist do Spotify ou do YouTube?",
             "Importe pelo link em Playlists. Depois, no menu da playlist, use Buscar novidades do link: o app mostra o que entrou e baixa só o que você aprovar."),
            ("O app pode continuar tocando com a janela fechada?",
             "Sim. Em Configurações, ligue Continuar tocando na bandeja. Ele fica ao lado do relógio, e por ali você pausa, pula ou sai de vez."),
            ("Como funcionam as transições entre músicas?",
             "Uma música emenda na outra sem pausa. Para misturar o final de uma com o começo da outra, ajuste o crossfade em Configurações → Som. Os clipes ficam de fora."),
            ("Como funcionam as letras?",
             "O app lê a letra que vem no arquivo ou num .lrc ao lado. As que faltam podem ser buscadas em Pendências da biblioteca, no menu “…” de Músicas: você liga a busca depois de ver o que é enviado. A tradução você cola na tela da letra."),
            ("Para que o app mede o som das músicas?",
             "Para o rádio por humor, o caminho entre músicas, a ordem por ritmo e tom e a transição sem silêncios. A conta é feita aqui, e nenhum áudio é enviado. Se o ritmo ou o tom saírem errados, corrija em Editar."),
            ("Como identifico uma música sem nome?",
             "Em Pendências da biblioteca. É preciso uma chave gratuita do AcoustID, colada em Configurações, Música e celular. Vai só a duração e uma impressão digital do som, nunca o áudio."),
            ("O celular pode controlar o computador?",
             "Sim, a partir da versão 2.7 dos dois. Pareie o celular e ligue o controle em Configurações, Música e celular. Só funciona na sua rede."),
            ("Onde vejo minha retrospectiva?",
             "No Início, na faixa Sua retrospectiva, ou pelo Ctrl + K. Ela soma o que tocou por mês e por ano, a partir desta versão, e o cartão pode ser salvo como PNG. O histórico só vai para o seu celular pareado, e só se você permitir."),
            ("Funciona offline?",
             "Sua biblioteca, a conversão de arquivos locais e o PDF funcionam offline. Downloads precisam de internet."),
        ]
    } else {
        &[
            ("How do I download a video or song?",
             "Paste the link in the Download Video/Music tab and click Download. You can adjust name, folder, format and quality before confirming."),
            ("A download failed. What now?",
             "In Settings → System, click \"Update yt-dlp\" (YouTube changes often). Also check diagnostics and the log."),
            ("How do I download a playlist?",
             "Paste the playlist link in the Download queue and pick the type (Music/Video). The queue expands into all items."),
            ("How do I transcribe a video?",
             "In Converter you can transcribe the song that is playing, one from your library or a local file. For a link, use the Video/Music tabs. Whisper is downloaded on first use (~150 MB)."),
            ("Where are the files?",
             "In the default download folder (set in Settings or the Folders tab). Each history item has open file/folder."),
            ("How do I add my songs to the library?",
             "In Songs, click Add folder or drop files on the window. Music you download joins on its own."),
            ("Where did Lumen Stream go?",
             concat!("It is this app. The name, symbol and colours changed to ", brand!(), ". Your files, history and settings are the same, in the same place.")),
            ("I used Lumen Music. Did I lose anything?",
             concat!("No. On first run ", brand!(), " copies songs, playlists, likes and paired phones. Lumen Music's data stays where it was.")),
            ("How do I take my songs to my phone?",
             "In Settings → Music and phone, turn sync on and click Pair a phone. Both must be on the same Wi-Fi."),
            ("Why do only some playlists show in the sidebar?",
             "The sidebar shows only the ones you pin. To pin or unpin, right-click the playlist (or use “…” inside it) and choose Pin to sidebar. They all stay in Playlists."),
            ("How do I change a song's name or cover?",
             "Right-click the cover or the name in any list, the player bar, full screen or the queue, and choose Edit song and cover. The pencil does the same. When changing the cover, drag and zoom the picture to frame it your way. Changes go into the file itself; if the format can't hold tags, they change in the app only."),
            ("What are the automatic playlists?",
             "Playlists has four lists the app builds on its own: most played, recently added, liked songs you haven't played in 30 days and never played. They stay on this computer. Create one from rules builds your own, by genre, year, artist and more."),
            ("An artist shows up split, or merged with another. How do I fix it?",
             "Open the artist and use the “…” menu: It's a single artist, Split artists, Merge with another artist or Not an artist. You can undo it, and the text inside the file never changes."),
            ("How do I edit several songs at once?",
             "Select the songs in the list and choose Edit. Only what you fill in changes, and you can undo it. Clean up titles shows each new name first."),
            ("How do I move everything to another computer?",
             "In Settings → System, create a backup and restore it on the other computer. It keeps the library, playlists, history, covers and settings; copy the music files yourself."),
            ("How do I follow a Spotify or YouTube playlist?",
             "Import it by link in Playlists. Later, use Check the link for new songs in the playlist menu: the app shows what was added and downloads only what you approve."),
            ("Can it keep playing with the window closed?",
             "Yes. In Settings, turn on Keep playing in the tray. It stays next to the clock, where you can pause, skip or quit."),
            ("How do transitions between songs work?",
             "One song follows the other with no pause. To blend the end of one into the start of the next, set the crossfade in Settings → Sound. Music videos are left out."),
            ("How do lyrics work?",
             "The app reads the lyrics inside the file or in a .lrc next to it. Missing ones can be looked up in Library to-dos, in the “…” menu of Songs: you turn the search on after seeing what is sent. You paste the translation on the lyrics screen."),
            ("Why does the app measure how songs sound?",
             "For mood radio, paths between songs, sorting by tempo and key and transitions without silence. It is computed here, and no audio is sent. If the tempo or key is wrong, fix it in Edit."),
            ("How do I identify a song with no name?",
             "In Library to-dos. You need a free AcoustID key, pasted in Settings, Music and phone. Only the duration and a sound fingerprint are sent, never the audio."),
            ("Can my phone control the computer?",
             "Yes, from version 2.7 on both. Pair the phone and turn control on in Settings, Music and phone. It only works on your own network."),
            ("Where is my recap?",
             "On Home, in the Your recap strip, or with Ctrl + K. It adds up what played per month and year, starting with this version, and the card can be saved as PNG. The history only goes to your paired phone, and only if you allow it."),
            ("Does it work offline?",
             "Your library, local file conversion and PDF work offline. Downloads need internet."),
        ]
    };

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new("FAQ")
                .color(theme::text_muted())
                .size(12.0)
                .family(theme::bold()),
        );
        ui.add_space(6.0);
        for (q, a) in faq {
            egui::CollapsingHeader::new(egui::RichText::new(*q).color(theme::text()))
                .id_salt(*q)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(*a).color(theme::text_muted()).size(13.0));
                });
        }
    });

    ui.add_space(16.0);

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new(if pt { "Atalhos de teclado" } else { "Keyboard shortcuts" })
                .color(theme::text_muted())
                .size(12.0)
                .family(theme::bold()),
        );
        ui.add_space(6.0);
        let shortcuts: &[(&str, &str)] = &[
            ("Ctrl + 1..7", if pt { "Ir para uma aba" } else { "Go to a tab" }),
            ("Ctrl + Tab", if pt { "Próxima aba / anterior (+Shift)" } else { "Next tab / previous (+Shift)" }),
            ("Ctrl + K", if pt { "Buscar músicas, artistas, playlists e ações" } else { "Search songs, artists, playlists and actions" }),
            (if pt { "Espaço" } else { "Space" }, if pt { "Tocar / pausar" } else { "Play / pause" }),
            ("Ctrl + ← →", if pt { "Música anterior / próxima" } else { "Previous / next song" }),
            ("Ctrl + ↑ ↓", "Volume"),
            ("Ctrl + L", if pt { "Curtir a música tocando" } else { "Like the song playing" }),
            ("Ctrl + M", if pt { "Mini player" } else { "Mini player" }),
            ("F11", if pt { "Tela cheia" } else { "Full screen" }),
            ("Tab", if pt { "Navegar entre campos" } else { "Move between fields" }),
            ("Enter", if pt { "Baixar (campo de URL)" } else { "Download (URL field)" }),
            ("Esc", if pt { "Cancelar / fechar diálogo" } else { "Cancel / close dialog" }),
        ];
        for (k, d) in shortcuts {
            ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(120.0, 18.0),
                    egui::Label::new(egui::RichText::new(*k).color(theme::accent_text()).monospace()),
                );
                ui.label(egui::RichText::new(*d).color(theme::text_muted()).size(13.0));
            });
        }
    });

    ui.add_space(16.0);

    if !app.deps_requested {
        app.deps_requested = true;
        app.refresh_deps();
    }
    let deps = app.deps_status.lock().unwrap().clone();
    let mut do_refresh = false;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(if pt { "Dependências" } else { "Dependencies" })
                    .color(theme::text_muted())
                    .size(12.0)
                    .family(theme::bold()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::ghost_button(if pt { "\u{e036} Verificar" } else { "\u{e036} Check" })).clicked() {
                    do_refresh = true;
                }
            });
        });
        ui.add_space(6.0);
        if deps.is_empty() {
            ui.label(
                egui::RichText::new(if pt { "Verificando..." } else { "Checking..." })
                    .color(theme::text_faint())
                    .size(12.0),
            );
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
        } else {
            for (name, ver) in &deps {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        egui::vec2(110.0, 18.0),
                        egui::Label::new(egui::RichText::new(name).color(theme::text()).size(12.0)),
                    );
                    ui.label(egui::RichText::new(ver).color(theme::text_muted()).size(12.0));
                });
            }
        }
    });
    if do_refresh {
        app.refresh_deps();
    }

    ui.add_space(16.0);

    let mut report = false;
    let mut suggest = false;
    let mut meta = false;
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new(if pt { "Suporte" } else { "Support" })
                .color(theme::text_muted())
                .size(12.0)
                .family(theme::bold()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(theme::accent_button(if pt { "\u{e5f4} Reportar bug" } else { "\u{e5f4} Report a bug" }))
                .clicked()
            {
                report = true;
            }
            if ui
                .add(theme::ghost_button(if pt { "\u{e2dc} Enviar sugestão" } else { "\u{e2dc} Send a suggestion" }))
                .clicked()
            {
                suggest = true;
            }
            if ui
                .add(theme::ghost_button(if pt { "ℹ Ver metadados de um arquivo" } else { "ℹ View file metadata" }))
                .clicked()
            {
                meta = true;
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(if pt {
                "\"Reportar bug\" e \"Enviar sugestão\" abrem um novo issue no GitHub já com um modelo."
            } else {
                "\"Report a bug\" and \"Send a suggestion\" open a new GitHub issue with a template."
            })
            .color(theme::text_faint())
            .size(12.0),
        );
    });

    if report {
        report_bug(app, pt);
    }
    if suggest {
        report_suggestion(app, pt);
    }
    if meta {
        if let Some(f) = rfd::FileDialog::new().pick_file() {
            app.show_metadata(f.to_string_lossy().to_string());
        }
    }
}

fn report_bug(app: &mut App, pt: bool) {
    let title = "Bug: ";
    let body = if pt {
        "**Descreva o que aconteceu:**\n- \n\n\
         **Passos para reproduzir:**\n1. \n\n\
         **Comportamento esperado:**\n- \n"
    } else {
        "**Describe what happened:**\n- \n\n\
         **Steps to reproduce:**\n1. \n\n\
         **Expected behavior:**\n- \n"
    };
    open_new_issue(app, pt, "bug", title, body);
}

fn report_suggestion(app: &mut App, pt: bool) {
    let title = if pt { "Sugestão: " } else { "Suggestion: " };
    let body = if pt {
        "**Qual é a sua ideia?**\n- \n\n\
         **Que problema ela resolve?**\n- \n\n\
         **Como você imagina que funcionaria?**\n- \n"
    } else {
        "**What's your idea?**\n- \n\n\
         **What problem does it solve?**\n- \n\n\
         **How would it work?**\n- \n"
    };
    open_new_issue(app, pt, "enhancement", title, body);
}

fn open_new_issue(app: &mut App, pt: bool, label: &str, title: &str, body: &str) {
    // Reserva: copia o modelo caso o link pré-preenchido exceda o limite do GitHub.
    theme::set_clipboard(&format!("{}\n\n{}", title, body));

    let url = format!(
        "https://github.com/Lumen-Connection/lumen-stream/issues/new?labels={}&title={}&body={}",
        percent_encode(label),
        percent_encode(title),
        percent_encode(body),
    );
    open::that(&url).ok();

    app.toast(
        if pt {
            "Abrindo o GitHub para você abrir um novo issue."
        } else {
            "Opening GitHub to file a new issue."
        },
        false,
    );
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
