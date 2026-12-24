//! Playlists inteligentes: listas calculadas na hora a partir da biblioteca. Não
//! são gravadas nem vão para o celular.

use std::collections::HashMap;

use super::library::Track;
use super::radio::noise;

/// Tamanho das listas que são um recorte do topo.
const TOP: usize = 50;
/// Há quanto tempo sem ouvir uma curtida passa a contar como parada.
const FORGOTTEN_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Smart {
    /// Renovada toda segunda; guardada, para não mudar no meio da semana.
    Week,
    MostPlayed,
    Recent,
    Forgotten,
    Unheard,
}

impl Smart {
    pub const ALL: [Smart; 5] = [Smart::Week, Smart::MostPlayed, Smart::Recent, Smart::Forgotten, Smart::Unheard];

    /// As faixas da lista, já na ordem de tocar. Arquivos sumidos ficam de fora. A da
    /// semana depende do histórico: vem de [`week`].
    pub fn ids(self, tracks: &[Track], now_ms: i64) -> Vec<i64> {
        let cutoff = now_ms - FORGOTTEN_AFTER_MS;
        let mut list: Vec<&Track> = tracks
            .iter()
            .filter(|t| !t.missing)
            .filter(|t| match self {
                Smart::Week => false,
                Smart::MostPlayed => t.play_count > 0,
                Smart::Recent => true,
                // Recém-chegada ou recém-curtida ainda não teve tempo de ficar parada.
                Smart::Forgotten => {
                    t.liked && t.last_played_at.max(t.liked_at).max(t.added_at) < cutoff
                }
                Smart::Unheard => t.play_count == 0,
            })
            .collect();
        match self {
            Smart::MostPlayed => list.sort_by_key(|t| (-t.play_count, -t.last_played_at, t.id)),
            Smart::Week | Smart::Recent | Smart::Unheard => list.sort_by_key(|t| (-t.added_at, -t.id)),
            // A que espera há mais tempo vem primeiro.
            Smart::Forgotten => list.sort_by_key(|t| (t.last_played_at, t.id)),
        }
        if matches!(self, Smart::MostPlayed | Smart::Recent) {
            list.truncate(TOP);
        }
        list.into_iter().map(|t| t.id).collect()
    }
}

/// A segunda-feira da semana de `ms`, no fuso daqui.
pub fn monday(ms: i64) -> chrono::NaiveDate {
    use chrono::{Datelike, Local, TimeZone};
    let d = Local.timestamp_millis_opt(ms).earliest().unwrap_or_else(Local::now).date_naive();
    d - chrono::Days::new(d.weekday().num_days_from_monday() as u64)
}

/// Metade do que mais se ouviu nas últimas semanas, um terço do que ficou parado e o
/// resto do que nunca tocou, misturados e sem juntar artistas. `plays` traz música e
/// quantas vezes tocou no período.
pub fn week(tracks: &[Track], plays: &HashMap<i64, i64>, now_ms: i64) -> Vec<i64> {
    const SIZE: usize = 30;
    let seed = chrono::Datelike::num_days_from_ce(&monday(now_ms)) as i64;
    let dice = |t: &Track| noise(t.id, seed);
    let cutoff = now_ms - FORGOTTEN_AFTER_MS;
    let have = || tracks.iter().filter(|t| !t.missing);
    let mut loved: Vec<&Track> = have().filter(|t| plays.get(&t.id).is_some_and(|n| *n > 0)).collect();
    loved.sort_by_key(|t| (std::cmp::Reverse(plays[&t.id]), dice(t)));
    loved.truncate(SIZE);
    // Das favoritas, um sorteio: senão seriam sempre as mesmas.
    loved.sort_by_key(|t| dice(t) % 1000 / plays[&t.id].max(1) as u64);
    let mut old: Vec<&Track> =
        have().filter(|t| (t.liked || t.play_count > 0) && t.last_played_at < cutoff && t.added_at < cutoff && !plays.contains_key(&t.id)).collect();
    old.sort_by_key(|t| (!t.liked, dice(t)));
    let mut new: Vec<&Track> = have().filter(|t| t.play_count == 0 && !t.liked).collect();
    new.sort_by_key(|t| dice(t));
    let (mut a, mut b, mut c) = (loved.into_iter(), old.into_iter(), new.into_iter());
    let mut out: Vec<&Track> = Vec::new();
    // De seis em seis: três ouvidas, duas paradas, uma nova. Faltando de um lado, os
    // outros completam.
    for i in 0..SIZE {
        let next = match i % 6 {
            0 | 2 | 4 => a.next().or_else(|| b.next()).or_else(|| c.next()),
            1 | 3 => b.next().or_else(|| c.next()).or_else(|| a.next()),
            _ => c.next().or_else(|| b.next()).or_else(|| a.next()),
        };
        let Some(t) = next else { break };
        if !out.iter().any(|x| x.id == t.id) {
            out.push(t);
        }
    }
    super::mix::spread(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const NOW: i64 = 1_000 * DAY;

    fn track(id: i64, plays: i64, added: i64, played: i64, liked: bool) -> Track {
        Track {
            id,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            path: String::new(),
            duration_ms: 0,
            color1: String::new(),
            color2: String::new(),
            liked,
            liked_at: if liked { added * DAY } else { 0 },
            added_at: added * DAY,
            play_count: plays,
            last_played_at: played * DAY,
            missing: false,
            ..Default::default()
        }
    }

    #[test]
    fn the_week_is_stable_mixed_and_new_next_monday() {
        let tracks: Vec<Track> = (0..90)
            .map(|i| match i % 3 {
                0 => track(i, 5, 10, 995, false),
                1 => track(i, 3, 10, 100, true),
                _ => track(i, 0, 10, 0, false),
            })
            .collect();
        let plays: HashMap<i64, i64> = (0..90).filter(|i| i % 3 == 0).map(|i| (i, 1 + i % 7)).collect();
        let a = week(&tracks, &plays, NOW);
        assert_eq!(a.len(), 30);
        assert_eq!(a, week(&tracks, &plays, NOW));
        let of = |k: i64| a.iter().filter(|i| **i % 3 == k).count();
        assert_eq!((of(0), of(1), of(2)), (15, 10, 5));
        assert_ne!(a, week(&tracks, &plays, NOW + 7 * DAY));
        assert_eq!(week(&tracks[..2], &HashMap::new(), NOW).len(), 1, "biblioteca pequena não quebra");
    }

    #[test]
    fn each_list_picks_and_orders_its_songs() {
        let mut tracks = vec![
            track(1, 9, 100, 999, true), // curtida ouvida ontem
            track(2, 2, 200, 900, true), // curtida parada
            track(3, 0, 300, 0, true),   // curtida antiga nunca ouvida
            track(4, 0, 998, 0, true),   // curtida que acabou de chegar
            track(5, 9, 400, 950, false),
            track(6, 7, 500, 500, true), // sumida
        ];
        tracks[5].missing = true;
        let ids = |s: Smart| s.ids(&tracks, NOW);
        assert_eq!(ids(Smart::MostPlayed), [1, 5, 2], "empate: a ouvida mais recentemente");
        assert_eq!(ids(Smart::Recent), [4, 5, 3, 2, 1]);
        assert_eq!(ids(Smart::Forgotten), [3, 2]);
        assert_eq!(ids(Smart::Unheard), [4, 3]);
    }

    #[test]
    fn the_top_lists_stop_at_fifty() {
        let tracks: Vec<Track> = (1..=80).map(|i| track(i, i, i, i, false)).collect();
        assert_eq!(Smart::MostPlayed.ids(&tracks, NOW).len(), TOP);
        assert_eq!(Smart::Recent.ids(&tracks, NOW)[0], 80);
        assert_eq!(Smart::Unheard.ids(&tracks, NOW), Vec::<i64>::new());
    }
}
