//! Letra colada + tempos da transcrição = LRC. O Whisper ouve a música e diz
//! *quando* cada trecho foi cantado; a letra colada diz *o que* foi cantado.
//! Aqui as duas se encontram: cada linha da letra ganha o tempo das palavras
//! que o Whisper reconheceu nela.

use super::scan::LyricLine;

/// Tempo (ms) e texto de uma linha já sincronizada.
pub type Timed = (i64, String);

/// Escreve `[mm:ss.cc]texto` (minutos podem passar de 59; tempo negativo vira 0).
pub fn format_lrc(lines: &[Timed]) -> String {
    let mut out = String::new();
    for (ms, text) in lines {
        out.push_str(&stamp(*ms));
        out.push_str(text.trim());
        out.push('\n');
    }
    out
}

pub fn stamp(ms: i64) -> String {
    let cs = (ms.max(0) + 5) / 10;
    format!("[{:02}:{:02}.{:02}]", cs / 6000, cs / 100 % 60, cs % 100)
}

/// Linhas com tempo de um LRC (o que o Whisper gerou). Linhas sem tempo ou vazias saem.
pub fn timed_lines(lrc: &str) -> Vec<Timed> {
    super::scan::parse_lyrics(lrc)
        .into_iter()
        .filter_map(|LyricLine { at_ms, text }| at_ms.map(|t| (t, text)))
        .filter(|(_, t)| !t.trim().is_empty())
        .collect()
}

/// Linhas cantadas da letra colada: sem linhas vazias nem rótulos como `[Refrão]`
/// ou `(Chorus)` sozinhos na linha.
pub fn lyric_lines(pasted: &str) -> Vec<String> {
    pasted
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let tag = (l.starts_with('[') && l.ends_with(']')) || (l.starts_with('(') && l.ends_with(')') && l.len() < 24);
            !tag
        })
        .map(str::to_string)
        .collect()
}

fn norm(word: &str) -> String {
    word.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Palavras iguais, ou com uma letra de diferença quando são longas (o Whisper erra um pouco).
fn same(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if x.len() < 4 || y.len() < 4 || x.len().abs_diff(y.len()) > 1 {
        return false;
    }
    if x.len() == y.len() {
        return x.iter().zip(&y).filter(|(p, q)| p != q).count() <= 1;
    }
    let (long, short) = if x.len() > y.len() { (&x, &y) } else { (&y, &x) };
    (0..long.len()).any(|skip| {
        long.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, c)| c).eq(short.iter())
    })
}

/// Palavras ouvidas, cada uma com o tempo estimado: espalhadas entre o início do
/// trecho e o início do seguinte.
fn heard_words(heard: &[Timed]) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    for (i, (start, text)) in heard.iter().enumerate() {
        let words: Vec<String> = text.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
        let end = heard.get(i + 1).map(|n| n.0).filter(|e| e > start).unwrap_or(start + 4000);
        for (k, w) in words.iter().enumerate() {
            out.push((w.clone(), start + (end - start) * k as i64 / words.len() as i64));
        }
    }
    out
}

/// Dá a cada linha da letra o tempo em que ela foi cantada.
///
/// As palavras da letra são casadas, em ordem, com as palavras ouvidas (maior
/// subsequência comum). A linha toma o tempo da primeira palavra casada; linha sem
/// nenhuma palavra casada fica entre as vizinhas. Sem nada casado, a letra é
/// espalhada pela duração ouvida. O resultado nunca volta no tempo.
pub fn align(lyrics: &[String], heard: &[Timed]) -> Vec<Timed> {
    if lyrics.is_empty() {
        return Vec::new();
    }
    let hw = heard_words(heard);
    // palavras da letra, com a linha de cada uma
    let lw: Vec<(String, usize)> = lyrics
        .iter()
        .enumerate()
        .flat_map(|(li, l)| l.split_whitespace().map(norm).filter(|w| !w.is_empty()).map(move |w| (w, li)))
        .collect();

    let (n, m) = (lw.len(), hw.len());
    // dp[i][j] = tamanho da maior subsequência comum de lw[i..] e hw[j..]
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if same(&lw[i].0, &hw[j].0) {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut anchor: Vec<Option<i64>> = vec![None; lyrics.len()];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if same(&lw[i].0, &hw[j].0) && dp[i][j] == dp[i + 1][j + 1] + 1 {
            anchor[lw[i].1].get_or_insert(hw[j].1);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let first = heard.first().map(|h| h.0).unwrap_or(0);
    let last = heard.last().map(|h| h.0 + 4000).unwrap_or(first);
    let times = fill_gaps(&anchor, first, last);
    lyrics.iter().cloned().zip(times).map(|(text, t)| (t, text)).collect()
}

/// Completa as linhas sem âncora por interpolação e garante ordem crescente.
fn fill_gaps(anchor: &[Option<i64>], first: i64, last: i64) -> Vec<i64> {
    let len = anchor.len();
    let known: Vec<(usize, i64)> = anchor.iter().enumerate().filter_map(|(i, t)| t.map(|t| (i, t))).collect();
    let mut out = vec![0i64; len];
    if known.is_empty() {
        let span = (last - first).max(len as i64 * 1000);
        for (i, t) in out.iter_mut().enumerate() {
            *t = first + span * i as i64 / len as i64;
        }
        return out;
    }
    for i in 0..len {
        let before = known.iter().rev().find(|(k, _)| *k <= i);
        let after = known.iter().find(|(k, _)| *k >= i);
        out[i] = match (before, after) {
            (Some(&(k, t)), _) if k == i => t,
            (Some(&(k1, t1)), Some(&(k2, t2))) => t1 + (t2 - t1) * (i - k1) as i64 / (k2 - k1) as i64,
            (Some(&(k1, t1)), None) => t1 + 3000 * (i - k1) as i64,
            (None, Some(&(k2, t2))) => (t2 - 3000 * (k2 - i) as i64).max(0),
            (None, None) => 0,
        };
    }
    let mut floor = 0;
    for t in &mut out {
        *t = (*t).max(floor);
        floor = *t;
    }
    out
}

/// LRC da letra colada, sincronizada pelos tempos do Whisper (`whisper_lrc`).
pub fn lrc_from_lyrics(pasted: &str, whisper_lrc: &str) -> String {
    format_lrc(&align(&lyric_lines(pasted), &timed_lines(whisper_lrc)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard() -> Vec<Timed> {
        vec![
            (1000, "hello darkness my old friend".into()),
            (6000, "i've come to talk with you again".into()),
            (12000, "because a vision softly creeping".into()),
        ]
    }

    #[test]
    fn stamps_are_minutes_seconds_centiseconds() {
        assert_eq!(stamp(0), "[00:00.00]");
        assert_eq!(stamp(83_450), "[01:23.45]");
        assert_eq!(stamp(3_725_004), "[62:05.00]");
        assert_eq!(stamp(-5), "[00:00.00]");
    }

    #[test]
    fn written_lrc_reads_back_the_same() {
        let lines = vec![(1500, "um".to_string()), (65_230, "dois".to_string())];
        let lrc = format_lrc(&lines);
        assert_eq!(lrc, "[00:01.50]um\n[01:05.23]dois\n");
        assert_eq!(timed_lines(&lrc), lines);
    }

    #[test]
    fn pasted_lyrics_drop_blanks_and_section_labels() {
        let got = lyric_lines("[Verso 1]\nlinha um\n\n  linha dois  \n(Chorus)\n");
        assert_eq!(got, vec!["linha um", "linha dois"]);
    }

    #[test]
    fn lines_take_the_time_of_what_was_heard_with_the_pasted_text() {
        // O Whisper errou "darkness" e "creeping"; a letra colada é a correta.
        let heard = vec![
            (1000, "hello darkless my old friend".to_string()),
            (6000, "i've come to talk with you again".to_string()),
            (12000, "because a vision softly creeping".to_string()),
        ];
        let lyrics = vec![
            "Hello darkness, my old friend".to_string(),
            "I've come to talk with you again".to_string(),
            "Because a vision softly creeping".to_string(),
        ];
        let got = align(&lyrics, &heard);
        assert_eq!(got[0], (1000, lyrics[0].clone()));
        assert_eq!(got[1].0, 6000);
        assert_eq!(got[2].0, 12000);
        assert_eq!(got[2].1, "Because a vision softly creeping");
    }

    #[test]
    fn a_line_nobody_heard_sits_between_its_neighbours() {
        let lyrics: Vec<String> =
            ["hello darkness my old friend", "ooh ooh aah", "because a vision softly creeping"].map(String::from).to_vec();
        let got = align(&lyrics, &heard());
        assert_eq!(got[0].0, 1000);
        assert_eq!(got[2].0, 12000);
        assert!(got[1].0 > 1000 && got[1].0 < 12000, "{:?}", got[1]);
    }

    #[test]
    fn repeated_chorus_matches_in_order() {
        let heard: Vec<Timed> = vec![
            (0, "la la love".into()),
            (5000, "verse words here".into()),
            (10000, "la la love".into()),
        ];
        let lyrics: Vec<String> = ["la la love", "verse words here", "la la love"].map(String::from).to_vec();
        let got: Vec<i64> = align(&lyrics, &heard).into_iter().map(|l| l.0).collect();
        assert_eq!(got, vec![0, 5000, 10000]);
    }

    #[test]
    fn times_never_go_backwards() {
        // A letra tem a ordem trocada em relação ao que se ouviu.
        let lyrics: Vec<String> =
            ["because a vision softly creeping", "hello darkness my old friend"].map(String::from).to_vec();
        let got = align(&lyrics, &heard());
        assert!(got[0].0 <= got[1].0);
    }

    #[test]
    fn with_nothing_in_common_the_lyrics_spread_over_the_song() {
        let lyrics: Vec<String> = ["xxxx", "yyyy", "zzzz"].map(String::from).to_vec();
        let got = align(&lyrics, &heard());
        assert_eq!(got.len(), 3);
        assert!(got[0].0 < got[1].0 && got[1].0 < got[2].0);
    }

    #[test]
    fn empty_inputs_are_harmless() {
        assert!(align(&[], &heard()).is_empty());
        let got = align(&["so letra".to_string()], &[]);
        assert_eq!(got.len(), 1);
        assert_eq!(lrc_from_lyrics("", ""), "");
    }

    #[test]
    fn end_to_end_from_pasted_text_and_whisper_lrc() {
        let whisper = "[00:01.00] hello darkness my old friend\n[00:06.00] i've come to talk with you again\n";
        let out = lrc_from_lyrics("Hello darkness, my old friend\n\nI've come to talk with you again", whisper);
        assert_eq!(out, "[00:01.00]Hello darkness, my old friend\n[00:06.00]I've come to talk with you again\n");
    }
}
