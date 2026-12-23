//! Limpa títulos vindos do YouTube: "JENNIE - ZEN (Official Video)" → "ZEN", de
//! JENNIE. Só propõe; quem grava é a tela, depois de a pessoa conferir.

use super::artists::{self, Rules};
use super::import::fold;

/// Palavras que só descrevem o vídeo.
const NOISE: [&str; 32] = [
    "official", "oficial", "music", "musica", "video", "videoclipe", "videoclip", "clipe", "clip", "lyric", "lyrics",
    "letra", "letras", "audio", "hd", "hq", "4k", "8k", "uhd", "1080p", "720p", "60fps", "visualizer", "visualiser",
    "mv", "legendado", "legendada", "remastered4k", "full", "completo", "com", "new",
];
/// Sozinhas não bastam: "(Music)" e "(New)" podem ser parte do nome.
const NEUTRAL: [&str; 5] = ["music", "musica", "full", "com", "new"];
const TAILS: [&str; 10] = [
    "official music video", "official lyric video", "official video", "official audio", "official visualizer",
    "lyric video", "video oficial", "clipe oficial", "audio oficial", "music video",
];
/// Quem publica, e não quem canta.
const CHANNEL: [&str; 11] = [
    "records", "recordings", "music", "vevo", "channel", "canal", "festival", "entertainment", "topic", "tv", "label",
];

fn is_noise(s: &str) -> bool {
    let f = fold(s);
    let mut words = f.split(' ').filter(|w| !w.is_empty()).peekable();
    words.peek().is_some()
        && f.split(' ').all(|w| NOISE.contains(&w))
        && f.split(' ').any(|w| !NEUTRAL.contains(&w))
}

fn is_channel(artist: &str) -> bool {
    let f = fold(artist);
    f.ends_with("vevo") || f.split(' ').any(|w| CHANNEL.contains(&w))
}

/// Tira os parênteses que só falam do vídeo; de "(Remix - Official Video)" fica "(Remix)".
fn brackets(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find(['(', '[', '【']) {
        let open = rest[at..].chars().next().unwrap_or('(');
        let close = match open {
            '(' => ')',
            '[' => ']',
            _ => '】',
        };
        let body = &rest[at + open.len_utf8()..];
        // Parêntese dentro de parêntese fica como está.
        let Some(end) = body.find(close).filter(|e| !body[..*e].contains(open)) else {
            out.push_str(&rest[..at + open.len_utf8()]);
            rest = body;
            continue;
        };
        out.push_str(&rest[..at]);
        let inner = &body[..end];
        let kept: Vec<&str> = inner.split(" - ").filter(|p| !is_noise(p)).collect();
        if !kept.is_empty() {
            out.push(open);
            out.push_str(&kept.join(" - "));
            out.push(close);
        }
        rest = &body[end + close.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn tail(s: &str) -> String {
    let mut s = s.trim().to_string();
    loop {
        let before = s.len();
        for sep in [" | ", " - ", " // ", " • "] {
            if let Some((head, last)) = s.rsplit_once(sep) {
                if is_noise(last) && !head.trim().is_empty() {
                    s = head.trim_end().to_string();
                }
            }
        }
        // "Música Official Video", sem nada separando.
        let words: Vec<&str> = s.split_whitespace().collect();
        for n in [3, 2] {
            if words.len() > n && TAILS.contains(&fold(&words[words.len() - n..].join(" ")).as_str()) {
                s = words[..words.len() - n].join(" ");
                break;
            }
        }
        if s.len() == before {
            return s;
        }
    }
}

/// Título e artista limpos. Sem nada a mudar, devolve os mesmos.
pub fn clean(title: &str, artist: &str) -> (String, String) {
    let mut t = tail(&brackets(title));
    let mut a = artist.trim().to_string();
    if let Some(name) = a.strip_suffix(" - Topic") {
        a = name.trim().to_string();
    }
    if let Some((left, right)) = t.split_once(" - ") {
        let (left, right) = (left.trim().to_string(), right.trim().to_string());
        let mine = artists::key(&a);
        let split = artists::split(&left, &Rules::default(), &Default::default());
        let credited = artists::split(&a, &Rules::default(), &Default::default());
        let among = credited.len() > 1 && credited.iter().any(|x| artists::key(x) == artists::key(&left));
        let same = artists::key(&left) == mine
            || among
            || split.iter().any(|x| artists::key(x) == mine)
            || (!mine.is_empty() && format!(" {} ", fold(&left)).contains(&format!(" {mine} ")));
        if !left.is_empty() && !right.is_empty() && (a.is_empty() || same || is_channel(&a)) {
            // O arquivo já credita mais gente do que o título: fica com ele.
            if !among || is_channel(&a) {
                a = left;
            }
            t = right;
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let quoted = [('"', '"'), ('“', '”')].iter().find_map(|(o, c)| {
        t.strip_prefix(*o)?.strip_suffix(*c).filter(|x| !x.contains([*o, *c]) && !x.is_empty())
    });
    let t = quoted.map(str::to_string).unwrap_or(t);
    if t.is_empty() { (title.trim().to_string(), artist.trim().to_string()) } else { (t, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(title: &str, artist: &str, want: (&str, &str)) {
        let got = clean(title, artist);
        assert_eq!((got.0.as_str(), got.1.as_str()), want);
    }

    #[test]
    fn video_titles_become_songs() {
        check("JENNIE - ZEN (Official Video)", "JENNIE", ("ZEN", "JENNIE"));
        check("JENNIE - F.T.S. (Official Lyric Video)", "JENNIE", ("F.T.S.", "JENNIE"));
        check("JENNIE & Dominic Fike - Love Hangover (Official Video)", "JENNIE", ("Love Hangover", "JENNIE & Dominic Fike"));
        check("The Weeknd, JENNIE, Lily-Rose Depp - One Of The Girls (Official Video)", "The Weeknd", ("One Of The Girls", "The Weeknd, JENNIE, Lily-Rose Depp"));
        check("Caleb Arredondo - Feeling Blue", "Kurate Music", ("Feeling Blue", "Caleb Arredondo"));
        check("JENNIE - with the IE (way up) (Open'er Festival 2026)", "Open'er Festival", ("with the IE (way up) (Open'er Festival 2026)", "JENNIE"));
        check("Tame Impala - Dracula (JENNIE Remix - Official Lyric Video) ft. JENNIE", "Tame Impala, JENNIE", ("Dracula (JENNIE Remix) ft. JENNIE", "Tame Impala, JENNIE"));
        check("JENNIE - Power Trip", "Atlantic Records, JENNIE", ("Power Trip", "JENNIE"));
        check("Legião Urbana - Tempo Perdido | Clipe Oficial", "", ("Tempo Perdido", "Legião Urbana"));
        check("Creep Official Video", "Radiohead", ("Creep", "Radiohead"));
        check("Song [4K] [Official Audio] HD", "X - Topic", ("Song HD", "X"));
        check("Artista - \"Nome\" (Vídeo Oficial)", "Artista", ("Nome", "Artista"));
    }

    #[test]
    fn real_names_are_left_alone() {
        for (t, a) in [
            ("Full Moon Full Life", "Lotus Juice"),
            ("Video Killed the Radio Star", "The Buggles"),
            ("Alive (Live)", "Pearl Jam"),
            ("One More Time (Radio Edit)", "Daft Punk"),
            ("Construção - Ao Vivo", "Chico Buarque"),
            ("Video", "India.Arie"),
            ("(Official Video)", "X"),
            ("Musica (New)", "X"),
            ("A (B (C)", "X"),
        ] {
            check(t, a, (t, a));
        }
    }
}
