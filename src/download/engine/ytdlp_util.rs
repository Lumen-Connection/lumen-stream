pub fn is_valid_url(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("http://") || u.starts_with("https://")
}

pub fn looks_like_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() {
        return false;
    }
    // ytsearch1:Artista - Faixa tem espaços: o resolve do Spotify devolve
    // esse esquema e o download precisa aceitar (senão faixa única e playlist
    // falham com "URL inválida").
    if u.to_ascii_lowercase().starts_with("ytsearch") && u.contains(':') {
        return true;
    }
    !u.contains(char::is_whitespace) && u.contains('.')
}

/// YouTube (e o esquema `ytsearch` do próprio yt-dlp). Usado para o fallback
/// de `player_client` após um 403 — não deve disparar em Vimeo/outros.
pub fn is_youtube_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() {
        return false;
    }
    let low = u.to_ascii_lowercase();
    if low.starts_with("ytsearch") && low.contains(':') {
        return true;
    }
    let rest = low
        .strip_prefix("https://")
        .or_else(|| low.strip_prefix("http://"))
        .unwrap_or(low.as_str());
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    host == "youtube.com"
        || host == "youtu.be"
        || host == "m.youtube.com"
        || host == "music.youtube.com"
        || host.ends_with(".youtube.com")
}

/// Detecta HTTP 403 no stderr do yt-dlp (case-insensitive).
pub fn is_http_403(stderr: &str) -> bool {
    let low = stderr.to_lowercase();
    low.contains("http error 403") || low.contains("403 forbidden")
}

// O que aconteceu e o que fazer, em português; `explain` passa para o inglês.
const BOT: &str = "O YouTube pediu para confirmar que não é um robô. Espere um pouco e tente de novo, ou use outra rede.";
const PRIVATE: &str = "Este vídeo é privado ou exige login. Use um link público.";
const AGE: &str = "Este vídeo tem restrição de idade e só abre com login. Use outro link.";
const GONE: &str = "Este vídeo saiu do ar ou não está disponível no seu país. Use outro link.";
const NO_FORMAT: &str = "Este vídeo não tem a qualidade pedida. Escolha outra e baixe de novo.";
const SPOTIFY: &str = "Link do Spotify: use a Fila com a playlist ou faixa. O áudio é buscado no YouTube.";
const UNSUPPORTED: &str = "O Volumen não baixa deste endereço. Confira o link ou use o de outro site.";
const NOT_FOUND: &str = "Não há nada neste endereço (404). Confira se o link está inteiro.";
/// Os do app, fora do yt-dlp.
pub const BAD_LINK: &str = "Este link não é válido. Cole o endereço inteiro, como https://exemplo.com/video.";
pub const MIXED: &str = "Nenhum formato serve para todos esses arquivos. Escolha arquivos do mesmo tipo.";
pub const NOT_CONVERTED: &str = "Nenhum arquivo foi convertido. Confira se eles abrem no computador e se há espaço em disco.";
pub const NO_VIDEO_DONE: &str = "Nenhum vídeo ficou pronto. Confira se os arquivos abrem no computador e tente de novo.";
const DEFAULT: &str = "Não deu para baixar. Tente de novo ou use outro link. Motivo: ";
/// Os dois que passam sozinhos: a fila tenta de novo.
pub const REFUSED: &str = "O site recusou o download (403). Espere alguns minutos e tente de novo.";
pub const OFFLINE: &str = "Sem conexão com o site. Confira a internet e tente de novo.";

const ENGLISH: [(&str, &str); 15] = [
    (BOT, "YouTube asked to confirm you're not a robot. Wait a little and try again, or use another network."),
    (PRIVATE, "This video is private or needs a login. Use a public link."),
    (AGE, "This video is age-restricted and only opens with a login. Use another link."),
    (GONE, "This video was taken down or isn't available in your country. Use another link."),
    (NO_FORMAT, "This video doesn't have the quality you asked for. Pick another one and download again."),
    (SPOTIFY, "Spotify link: use the Queue with the playlist or track. The audio is found on YouTube."),
    (UNSUPPORTED, "Volumen can't download from this address. Check the link or use one from another site."),
    (NOT_FOUND, "There's nothing at this address (404). Check that the link is complete."),
    (BAD_LINK, "This link isn't valid. Paste the whole address, like https://example.com/video."),
    (MIXED, "No format works for all of these files. Pick files of the same type."),
    (NOT_CONVERTED, "No file was converted. Check that they open on this computer and that there is disk space."),
    (NO_VIDEO_DONE, "No video was finished. Check that the files open on this computer and try again."),
    (DEFAULT, "Couldn't download. Try again or use another link. Reason: "),
    (REFUSED, "The site refused the download (403). Wait a few minutes and try again."),
    (OFFLINE, "Can't reach the site. Check your internet and try again."),
];

/// Um erro de `friendly_error` no idioma do app. O que não é dele passa igual.
pub fn explain(error: &str, pt: bool) -> String {
    let known = ENGLISH.iter().find(|(a, _)| !pt && error.starts_with(a));
    known.map_or_else(|| error.to_string(), |(a, b)| error.replacen(a, b, 1))
}

pub fn friendly_error(stderr: &str) -> String {
    let low = stderr.to_lowercase();
    let known = if low.contains("not a bot") {
        // "Sign in to confirm you're not a bot": o vídeo é público, quem desconfiou foi o YouTube.
        Some(BOT)
    } else if low.contains("private video") {
        Some(PRIVATE)
    } else if low.contains("confirm your age") || low.contains("age-restricted") || low.contains("age restricted") {
        Some(AGE)
    } else if low.contains("sign in to confirm") {
        Some(PRIVATE)
    } else if low.contains("video unavailable") || low.contains("this video is not available") {
        Some(GONE)
    } else if low.contains("requested format is not available") {
        Some(NO_FORMAT)
    } else if (low.contains("unsupported url") || low.contains("do not open an issue") || low.contains("is not a valid url"))
        && (low.contains("spotify") || stderr.contains("spotify.com") || stderr.contains("open.spotify"))
    {
        // Spotify é DRM: o app resolve metadados e busca no YouTube.
        Some(SPOTIFY)
    } else if low.contains("unsupported url") || low.contains("is not a valid url") {
        Some(UNSUPPORTED)
    } else if is_http_403(stderr) {
        Some(REFUSED)
    } else if low.contains("http error 404") {
        Some(NOT_FOUND)
    } else if low.contains("getaddrinfo")
        || low.contains("failed to resolve")
        || low.contains("unable to download webpage")
        || low.contains("temporary failure in name resolution")
        || low.contains("connection")
    {
        Some(OFFLINE)
    } else {
        None
    };

    match known {
        Some(msg) => msg.to_string(),
        None => {
            let last = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("erro desconhecido");
            format!("{DEFAULT}{}", last.trim())
        }
    }
}

/// Remove o prefixo de índice de formato ("1: [download] ...") que o yt-dlp usa
/// quando baixa dois formatos em paralelo (ex.: live DVR com vídeo+áudio).
fn strip_format_index(line: &str) -> &str {
    let t = line.trim_start();
    if let Some((idx, rest)) = t.split_once(": ") {
        if !idx.is_empty() && idx.len() <= 3 && idx.chars().all(|c| c.is_ascii_digit()) {
            return rest.trim_start();
        }
    }
    t
}

pub(super) fn parse_ytdlp_percent(line: &str) -> Option<f64> {
    let l = strip_format_index(line);
    if !l.starts_with("[download]") {
        return None;
    }
    let token = l.split_whitespace().find(|t| t.ends_with('%'))?;
    token
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .map(|v| (v / 100.0).clamp(0.0, 1.0))
}

pub(super) fn parse_ytdlp_speed(line: &str) -> Option<f64> {
    let l = strip_format_index(line);
    if !l.starts_with("[download]") {
        return None;
    }
    let tok = l.split_whitespace().find(|t| t.ends_with("/s"))?;
    let body = tok.trim_end_matches("/s");
    let split = body.find(|c: char| c.is_alphabetic()).unwrap_or(body.len());
    let (num, unit) = body.split_at(split);
    let value: f64 = num.parse().ok()?;
    let mult = match unit {
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "KiB" => 1024.0,
        "GB" => 1_000_000_000.0,
        "MB" => 1_000_000.0,
        "KB" | "kB" => 1000.0,
        "B" | "" => 1.0,
        _ => return None,
    };
    Some(value * mult)
}

pub(super) fn parse_ytdlp_eta(line: &str) -> Option<u64> {
    let l = strip_format_index(line);
    if !l.starts_with("[download]") {
        return None;
    }
    let mut it = l.split_whitespace();
    let tok = loop {
        match it.next() {
            Some("ETA") => break it.next()?,
            Some(_) => continue,
            None => return None,
        }
    };
    let mut secs = 0u64;
    for p in tok.split(':') {
        secs = secs * 60 + p.parse::<u64>().ok()?;
    }
    Some(secs)
}

/// Extrai o total baixado de uma linha do yt-dlp (ex.: "[download]  30.56MiB at ...").
pub(super) fn parse_ytdlp_size(line: &str) -> Option<u64> {
    let l = strip_format_index(line);
    if !l.starts_with("[download]") {
        return None;
    }
    for tok in l.split_whitespace() {
        let unit_mul = if let Some(n) = tok.strip_suffix("GiB") {
            Some((n, 1024.0 * 1024.0 * 1024.0))
        } else if let Some(n) = tok.strip_suffix("MiB") {
            Some((n, 1024.0 * 1024.0))
        } else if let Some(n) = tok.strip_suffix("KiB") {
            Some((n, 1024.0))
        } else {
            None
        };
        if let Some((num, mul)) = unit_mul {
            if let Ok(v) = num.parse::<f64>() {
                return Some((v * mul) as u64);
            }
        }
    }
    None
}

pub(super) fn ytdlp_error(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("erro desconhecido");
    format!("yt-dlp: {}", last)
}

/// Detecta o estágio a partir de uma linha do yt-dlp.
/// Retorna `None` para linhas que não mudam o estágio corrente (desconhecidas
/// ou de progresso de download sem troca de fase).
pub(super) fn stage_from_ytdlp_line(line: &str) -> Option<super::models::Stage> {
    use super::models::Stage;
    let l = strip_format_index(line);
    // Prefixos de pós-processamento do yt-dlp: merge, extração de áudio,
    // thumbnail, conversão de vídeo e fixup de HLS.
    const POST: &[&str] = &[
        "[Merger]",
        "[ExtractAudio]",
        "[EmbedThumbnail]",
        "[VideoConvertor]",
        "[FixupM3u8]",
        "[EmbedSubtitle]",
        "[Metadata]",
        "[MoveFiles]",
    ];
    if POST.iter().any(|p| l.starts_with(p)) {
        return Some(Stage::PostProcessing);
    }
    if l.starts_with("[download]") {
        return Some(Stage::Downloading);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_url_requires_http_scheme() {
        assert!(is_valid_url("https://youtube.com/watch?v=x"));
        assert!(is_valid_url("  http://a.com  "));
        assert!(!is_valid_url("youtube.com/watch"));
        assert!(!is_valid_url(""));
    }

    #[test]
    fn looks_like_url_heuristic() {
        assert!(looks_like_url("youtube.com/watch"));
        assert!(!looks_like_url("apenas texto com espaço.com"));
        assert!(!looks_like_url("semponto"));
        assert!(!looks_like_url(""));
        // Spotify resolve → ytsearch1:Artista - Faixa (com espaços).
        assert!(looks_like_url("ytsearch1:Artista - Faixa"));
        assert!(looks_like_url("ytsearch1:onlyoneword"));
    }

    #[test]
    fn is_http_403_detects_known_patterns() {
        assert!(is_http_403("ERROR: HTTP Error 403: Forbidden"));
        assert!(is_http_403("http error 403: Forbidden"));
        assert!(is_http_403("unable to download video data: HTTP Error 403"));
        assert!(is_http_403("403 Forbidden"));
        assert!(is_http_403("got 403 forbidden from youtube"));
        assert!(!is_http_403("HTTP Error 404: Not Found"));
        assert!(!is_http_403("HTTP Error 500: Internal Server Error"));
        assert!(!is_http_403("video unavailable"));
        assert!(!is_http_403(""));
    }

    #[test]
    fn is_youtube_url_matches_hosts_and_ytsearch() {
        assert!(is_youtube_url("https://youtube.com/watch?v=x"));
        assert!(is_youtube_url("https://www.youtube.com/watch?v=x"));
        assert!(is_youtube_url("https://youtu.be/7WwPkAa9kZQ"));
        assert!(is_youtube_url("https://m.youtube.com/watch?v=x"));
        assert!(is_youtube_url("https://music.youtube.com/watch?v=x"));
        assert!(is_youtube_url("ytsearch1:Artista - Faixa"));
        assert!(is_youtube_url("youtube.com/watch?v=x"));
        assert!(!is_youtube_url("https://vimeo.com/123"));
        assert!(!is_youtube_url("https://example.com/youtube.com"));
        assert!(!is_youtube_url("https://notyoutube.com/watch"));
        assert!(!is_youtube_url(""));
    }

    #[test]
    fn friendly_error_spotify_is_actionable() {
        let msg = friendly_error(
            "ERROR: [spotify] open.spotify.com/playlist/x: Please DO NOT open an issue, unless… Unsupported URL",
        );
        assert!(msg.to_lowercase().contains("spotify"), "{msg}");
        assert!(!msg.contains("DO NOT open"), "{msg}");
    }

    #[test]
    fn friendly_error_maps_known_patterns() {
        assert_eq!(
            friendly_error("ERROR: Private video"),
            PRIVATE
        );
        assert_eq!(
            friendly_error("ERROR: Sign in to confirm your age"),
            AGE
        );
        assert_eq!(
            friendly_error("ERROR: [youtube] x: Sign in to confirm you’re not a bot. Use --cookies"),
            BOT
        );
        assert_eq!(friendly_error("Video unavailable"), GONE);
        assert_eq!(
            friendly_error("HTTP Error 403: Forbidden"),
            REFUSED
        );
        assert_eq!(
            friendly_error("HTTP Error 404: Not Found"),
            NOT_FOUND
        );
        assert_eq!(
            friendly_error("getaddrinfo failed"),
            OFFLINE
        );
    }

    #[test]
    fn every_known_error_has_an_english_text() {
        for (pt, en) in ENGLISH {
            assert_eq!(explain(pt, true), pt);
            assert_eq!(explain(pt, false), en);
        }
        assert_eq!(explain(&friendly_error("ERROR: boom"), false), "Couldn't download. Try again or use another link. Reason: ERROR: boom");
        assert_eq!(explain("outra coisa", false), "outra coisa");
    }

    #[test]
    fn friendly_error_falls_back_to_last_line() {
        assert_eq!(
            friendly_error("linha 1\nERROR: boom\n\n"),
            "Não deu para baixar. Tente de novo ou use outro link. Motivo: ERROR: boom"
        );
        assert_eq!(friendly_error(""), "Não deu para baixar. Tente de novo ou use outro link. Motivo: erro desconhecido");
    }

    #[test]
    fn percent_parses_download_lines() {
        let line = "[download]  45.2% of 100.00MiB at 1.00MiB/s ETA 00:30";
        assert_eq!(parse_ytdlp_percent(line), Some(0.452));
        // Prefixo de índice de formato (download paralelo de vídeo+áudio).
        assert_eq!(parse_ytdlp_percent(&format!("1: {line}")), Some(0.452));
    }

    #[test]
    fn percent_ignores_other_lines_and_clamps() {
        assert_eq!(parse_ytdlp_percent("[youtube] extraindo"), None);
        assert_eq!(parse_ytdlp_percent("[download] sem porcentagem"), None);
        assert_eq!(
            parse_ytdlp_percent("[download] 150.0% of ~10MiB"),
            Some(1.0)
        );
    }

    #[test]
    fn speed_parses_binary_and_decimal_units() {
        let l = |s: &str| format!("[download] 10.0% of 1MiB at {s} ETA 00:01");
        assert_eq!(parse_ytdlp_speed(&l("1.00MiB/s")), Some(1024.0 * 1024.0));
        assert_eq!(parse_ytdlp_speed(&l("500.00KiB/s")), Some(500.0 * 1024.0));
        assert_eq!(parse_ytdlp_speed(&l("2MB/s")), Some(2_000_000.0));
        assert_eq!(parse_ytdlp_speed("[youtube] x"), None);
    }

    #[test]
    fn eta_parses_mm_ss_and_hh_mm_ss() {
        assert_eq!(
            parse_ytdlp_eta("[download] 10.0% of 1MiB at 1MiB/s ETA 00:30"),
            Some(30)
        );
        assert_eq!(
            parse_ytdlp_eta("[download] 10.0% of 1MiB at 1MiB/s ETA 1:02:03"),
            Some(3723)
        );
        assert_eq!(parse_ytdlp_eta("[download] sem eta"), None);
    }

    #[test]
    fn size_parses_downloaded_total() {
        assert_eq!(
            parse_ytdlp_size("[download]  30.56MiB at 2.00MiB/s"),
            Some((30.56f64 * 1024.0 * 1024.0) as u64)
        );
        assert_eq!(parse_ytdlp_size("[download] 100% concluído"), None);
    }

    #[test]
    fn strip_format_index_only_removes_short_numeric_prefix() {
        assert_eq!(strip_format_index("1: [download] x"), "[download] x");
        assert_eq!(strip_format_index("[download] x"), "[download] x");
        // "1234: " não é índice de formato (mais de 3 dígitos).
        assert_eq!(strip_format_index("1234: resto"), "1234: resto");
    }

    #[test]
    fn ytdlp_error_uses_last_nonempty_line() {
        assert_eq!(ytdlp_error(b"aviso\nerro fatal\n\n"), "yt-dlp: erro fatal");
        assert_eq!(ytdlp_error(b""), "yt-dlp: erro desconhecido");
    }

    #[test]
    fn stage_from_merger_is_post_processing() {
        use super::super::models::Stage;
        assert_eq!(
            stage_from_ytdlp_line("[Merger] Merging formats into \"x.mkv\""),
            Some(Stage::PostProcessing)
        );
        assert_eq!(
            stage_from_ytdlp_line("[ExtractAudio] Destination: a.mp3"),
            Some(Stage::PostProcessing)
        );
        assert_eq!(
            stage_from_ytdlp_line("[EmbedThumbnail] ffmpeg: Adding thumbnail"),
            Some(Stage::PostProcessing)
        );
        assert_eq!(
            stage_from_ytdlp_line("[VideoConvertor] Converting video"),
            Some(Stage::PostProcessing)
        );
        assert_eq!(
            stage_from_ytdlp_line("[FixupM3u8] Fixing MPEG-TS"),
            Some(Stage::PostProcessing)
        );
    }

    #[test]
    fn stage_from_download_line_is_downloading() {
        use super::super::models::Stage;
        assert_eq!(
            stage_from_ytdlp_line("[download] 45% of 10MiB at 1MiB/s ETA 00:10"),
            Some(Stage::Downloading)
        );
        // Prefixo de índice de formato (download paralelo).
        assert_eq!(
            stage_from_ytdlp_line("1: [download] 10% of 1MiB"),
            Some(Stage::Downloading)
        );
    }

    #[test]
    fn stage_from_unknown_line_does_not_change() {
        assert_eq!(stage_from_ytdlp_line("[youtube] Extracting URL"), None);
        assert_eq!(stage_from_ytdlp_line("WARNING: something"), None);
        assert_eq!(stage_from_ytdlp_line(""), None);
    }
}
