//! Playlists inteligentes: listas calculadas na hora a partir da biblioteca. Não
//! são gravadas nem vão para o celular.

use super::library::Track;

/// Tamanho das listas que são um recorte do topo.
const TOP: usize = 50;
/// Há quanto tempo sem ouvir uma curtida passa a contar como parada.
const FORGOTTEN_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Smart {
    MostPlayed,
    Recent,
    Forgotten,
    Unheard,
}

impl Smart {
    pub const ALL: [Smart; 4] = [Smart::MostPlayed, Smart::Recent, Smart::Forgotten, Smart::Unheard];

    /// As faixas da lista, já na ordem de tocar. Arquivos sumidos ficam de fora.
    pub fn ids(self, tracks: &[Track], now_ms: i64) -> Vec<i64> {
        let cutoff = now_ms - FORGOTTEN_AFTER_MS;
        let mut list: Vec<&Track> = tracks
            .iter()
            .filter(|t| !t.missing)
            .filter(|t| match self {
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
            Smart::Recent | Smart::Unheard => list.sort_by_key(|t| (-t.added_at, -t.id)),
            // A que espera há mais tempo vem primeiro.
            Smart::Forgotten => list.sort_by_key(|t| (t.last_played_at, t.id)),
        }
        if matches!(self, Smart::MostPlayed | Smart::Recent) {
            list.truncate(TOP);
        }
        list.into_iter().map(|t| t.id).collect()
    }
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
