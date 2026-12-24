//! Fila de reprodução. Lógica pura: só ids, sem áudio nem banco.
//!
//! São duas filas. O **contexto** é a lista de onde a música saiu (playlist,
//! curtidas, busca). A **fila manual** é o que o usuário pôs com "Adicionar à
//! fila": toca primeiro, uma vez só, e depois o contexto segue de onde parou.

use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
    pub fn from_u8(n: u8) -> Self {
        match n {
            1 => Repeat::All,
            2 => Repeat::One,
            _ => Repeat::Off,
        }
    }
    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayQueue {
    pub current: Option<i64>,
    pub context: Vec<i64>,
    pub context_name: String,
    /// Ordem em que o contexto toca: índices em `context`, embaralhados ou não.
    order: Vec<usize>,
    /// Onde estamos em `order`. Não muda enquanto toca a fila manual.
    cursor: Option<usize>,
    pub user: Vec<i64>,
    pub shuffle: bool,
    pub repeat: Repeat,
    seed: u64,
    /// Para o aleatório não repetir o que acabou de tocar nem juntar um artista.
    /// `None` = sorteio puro. A cópia do `peek` só leva a referência.
    hints: Option<Arc<HashMap<i64, Hint>>>,
}

/// O que o aleatório leva em conta de cada música.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hint {
    pub artist: u64,
    /// Há quanto tempo tocou, em horas; `u32::MAX` = nunca.
    pub hours_ago: u32,
}

/// Tocada há menos que isto vai para o fim do sorteio.
const RECENT_HOURS: u32 = 24;
/// Quantas músicas devem separar duas do mesmo artista.
const APART: usize = 3;

impl PlayQueue {
    pub fn new(seed: u64) -> Self {
        PlayQueue { seed: seed | 1, ..Default::default() }
    }

    /// xorshift64: aqui basta variar, não precisa ser criptográfico.
    fn random(&mut self, below: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % below.max(1) as u64) as usize
    }

    /// Começa a tocar `track` dentro de `context`.
    pub fn play(&mut self, track: i64, context: Vec<i64>, name: &str) {
        self.context = context;
        self.context_name = name.to_string();
        self.current = Some(track);
        let at = self.context.iter().position(|t| *t == track);
        self.rebuild(at);
    }

    /// Toca o contexto inteiro; no aleatório, a primeira também é sorteada.
    pub fn play_all(&mut self, context: Vec<i64>, name: &str) -> Option<i64> {
        if context.is_empty() {
            return None;
        }
        let first = if self.shuffle { self.random(context.len()) } else { 0 };
        let track = context[first];
        self.play(track, context, name);
        Some(track)
    }

    /// Refaz `order` mantendo a faixa do contexto que está tocando (`at`) na vez.
    fn rebuild(&mut self, at: Option<usize>) {
        let n = self.context.len();
        self.order = (0..n).collect();
        if self.shuffle {
            for i in (1..n).rev() {
                let j = self.random(i + 1);
                self.order.swap(i, j);
            }
            self.freshen(at);
            // A atual vai para o começo: o sorteio é do que vem depois dela.
            if let Some(i) = at.and_then(|at| self.order.iter().position(|o| *o == at)) {
                self.order.swap(0, i);
            }
            self.cursor = at.map(|_| 0);
        } else {
            self.cursor = at;
        }
    }

    pub fn set_hints(&mut self, hints: Option<HashMap<i64, Hint>>) {
        self.hints = hints.map(Arc::new);
    }

    /// Arruma o sorteio: as tocadas há pouco vão para o fim e o mesmo artista não
    /// vem em seguida enquanto houver outro. A ordem sorteada só muda onde precisa.
    fn freshen(&mut self, at: Option<usize>) {
        let Some(hints) = self.hints.clone() else { return };
        let of = |i: usize| self.context.get(i).and_then(|t| hints.get(t)).copied().unwrap_or(Hint { artist: 0, hours_ago: u32::MAX });
        let (mut left, recent): (Vec<usize>, Vec<usize>) = self.order.iter().partition(|i| of(**i).hours_ago >= RECENT_HOURS);
        left.extend(recent);
        let mut out: Vec<usize> = Vec::with_capacity(left.len());
        if let Some(i) = at.and_then(|at| left.iter().position(|o| *o == at)) {
            out.push(left.remove(i));
        }
        // Olha só um pouco à frente: basta para separar, e uma lista enorme não pesa.
        const LOOK: usize = 40;
        let mut left: std::collections::VecDeque<usize> = left.into();
        while !left.is_empty() {
            let near: Vec<u64> = out.iter().rev().take(APART).map(|i| of(*i).artist).filter(|a| *a != 0).collect();
            // Não dando para afastar de todas, ao menos não repete a última.
            let pick = (0..=near.len()).rev().find_map(|n| {
                left.iter().take(LOOK).position(|i| !near[..n].contains(&of(*i).artist))
            });
            out.extend(left.remove(pick.unwrap_or(0)));
        }
        self.order = out;
    }

    /// Próxima faixa, ou `None` quando acabou. `auto` é o fim natural da música;
    /// nesse caso "repetir uma" repete, mas o botão de avançar avança.
    pub fn next(&mut self, auto: bool) -> Option<i64> {
        if auto && self.repeat == Repeat::One {
            return self.current;
        }
        if !self.user.is_empty() {
            let t = self.user.remove(0);
            self.current = Some(t);
            return Some(t);
        }
        if self.order.is_empty() {
            return None;
        }
        let mut i = self.cursor.map_or(0, |c| c + 1);
        if i >= self.order.len() {
            if self.repeat == Repeat::Off {
                return None;
            }
            if self.shuffle && self.order.len() > 1 {
                // Nova volta, novo sorteio, sem repetir em seguida a que acabou.
                let last = self.order[self.order.len() - 1];
                self.rebuild(None);
                if self.order[0] == last {
                    self.order.swap(0, 1);
                }
            }
            i = 0;
        }
        self.go(i)
    }

    /// O que [`next`](Self::next) vai devolver quando a música acabar, sem andar.
    /// A cópia leva a semente junto, então vale até para o sorteio de uma volta nova.
    pub fn peek(&self) -> Option<i64> {
        self.clone().next(true)
    }

    /// Faixa anterior no contexto. No começo da lista não há anterior (a não ser
    /// repetindo tudo) e quem chama só volta a música ao início.
    pub fn prev(&mut self) -> Option<i64> {
        let i = match self.cursor? {
            0 if self.repeat == Repeat::Off => return None,
            0 => self.order.len().checked_sub(1)?,
            // Vindo de uma faixa da fila manual, volta para a que ela interrompeu.
            c if self.current != self.context.get(self.order[c]).copied() => c,
            c => c - 1,
        };
        self.go(i)
    }

    fn go(&mut self, i: usize) -> Option<i64> {
        let t = *self.context.get(*self.order.get(i)?)?;
        self.cursor = Some(i);
        self.current = Some(t);
        Some(t)
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle != on {
            self.shuffle = on;
            let at = self.cursor.and_then(|c| self.order.get(c)).copied();
            self.rebuild(at);
        }
    }

    pub fn enqueue(&mut self, tracks: &[i64]) {
        self.user.extend_from_slice(tracks);
    }

    pub fn enqueue_next(&mut self, tracks: &[i64]) {
        self.user.splice(0..0, tracks.iter().copied());
    }

    pub fn move_user(&mut self, from: usize, to: usize) {
        if from < self.user.len() && to < self.user.len() {
            let t = self.user.remove(from);
            self.user.insert(to, t);
        }
    }

    /// O que o contexto ainda vai tocar, na ordem real (inclusive no aleatório).
    pub fn upcoming(&self) -> Vec<i64> {
        let from = self.cursor.map_or(0, |c| c + 1).min(self.order.len());
        self.order[from..].iter().filter_map(|i| self.context.get(*i).copied()).collect()
    }

    /// Pula direto para a n-ésima de `upcoming`.
    pub fn jump_upcoming(&mut self, n: usize) -> Option<i64> {
        self.go(self.cursor.map_or(0, |c| c + 1) + n)
    }

    /// Índice da faixa atual em `context` (formato salvo no banco).
    pub fn context_index(&self) -> i64 {
        self.cursor.and_then(|c| self.order.get(c)).map_or(-1, |i| *i as i64)
    }

    pub fn restore(
        &mut self,
        current: Option<i64>,
        context: Vec<i64>,
        index: i64,
        name: &str,
        user: Vec<i64>,
    ) {
        let at = usize::try_from(index)
            .ok()
            .filter(|i| *i < context.len())
            .or_else(|| context.iter().position(|t| Some(*t) == current));
        self.current = current;
        self.context = context;
        self.context_name = name.to_string();
        self.user = user;
        self.rebuild(at);
    }

    /// Esquece faixas que saíram da biblioteca.
    pub fn retain(&mut self, exists: impl Fn(i64) -> bool) {
        self.user.retain(|t| exists(*t));
        if self.context.iter().all(|t| exists(*t)) {
            return;
        }
        let playing: Vec<i64> = self.order.iter().map(|i| self.context[*i]).collect();
        let cursor = self.cursor.map_or(0, |c| c + 1);
        // Quantas das que já passaram continuam existindo.
        let before = playing[..cursor].iter().filter(|t| exists(**t)).count();
        let kept: Vec<usize> = (0..self.context.len()).filter(|i| exists(self.context[*i])).collect();
        let remap = |old: usize| kept.iter().position(|k| *k == old);
        self.order = self.order.iter().filter_map(|i| remap(*i)).collect();
        self.context = kept.iter().map(|i| self.context[*i]).collect();
        self.cursor = before.checked_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(n: i64) -> PlayQueue {
        let mut q = PlayQueue::new(42);
        q.play(1, (1..=n).collect(), "t");
        q
    }

    #[test]
    fn walks_the_context_and_stops_at_the_end() {
        let mut q = queue(3);
        assert_eq!((q.next(true), q.next(true), q.next(true)), (Some(2), Some(3), None));
        assert_eq!(q.current, Some(3), "parar no fim não perde a faixa atual");
        q.repeat = Repeat::All;
        assert_eq!(q.next(true), Some(1));
    }

    #[test]
    fn repeat_one_only_applies_to_natural_end() {
        let mut q = queue(3);
        q.repeat = Repeat::One;
        assert_eq!(q.next(true), Some(1));
        assert_eq!(q.next(false), Some(2), "o botão avançar sempre avança");
    }

    #[test]
    fn manual_queue_plays_first_and_context_resumes() {
        let mut q = queue(3);
        q.enqueue(&[90, 91]);
        q.enqueue_next(&[80]);
        let got: Vec<_> = std::iter::from_fn(|| q.next(true)).collect();
        assert_eq!(got, [80, 90, 91, 2, 3]);
    }

    #[test]
    fn previous_walks_back_and_returns_from_a_detour() {
        let mut q = queue(3);
        assert_eq!(q.prev(), None, "na primeira não há anterior");
        q.next(false);
        q.enqueue(&[90]);
        q.next(false);
        assert_eq!(q.prev(), Some(2), "volta à faixa que a fila interrompeu");
        assert_eq!(q.prev(), Some(1));
    }

    #[test]
    fn shuffle_plays_everything_once_starting_from_current() {
        let mut q = queue(50);
        q.set_shuffle(true);
        let upcoming = q.upcoming();
        let mut got: Vec<i64> = std::iter::from_fn(|| q.next(true)).collect();
        assert_eq!(got, upcoming, "a fila mostrada é a que toca");
        assert_ne!(got, (2..=50).collect::<Vec<_>>());
        got.sort();
        assert_eq!(got, (2..=50).collect::<Vec<_>>());
        // Desligar volta para a ordem da lista a partir da atual.
        let cur = q.current.unwrap();
        q.set_shuffle(false);
        assert_eq!(q.upcoming(), (cur + 1..=50).collect::<Vec<_>>());
    }

    #[test]
    fn fresh_shuffle_spreads_artists_and_leaves_recent_songs_for_last() {
        for seed in 1..30 {
            let mut q = PlayQueue::new(seed);
            // 40 músicas de 5 artistas; as dez primeiras tocaram hoje.
            let hint = |i: i64| Hint { artist: 1 + i as u64 % 5, hours_ago: if i <= 10 { 2 } else { u32::MAX } };
            q.set_hints(Some((1..=40).map(|i| (i, hint(i))).collect()));
            q.play(20, (1..=40).collect(), "t");
            q.set_shuffle(true);
            let got: Vec<i64> = std::iter::once(20).chain(q.upcoming()).collect();
            assert_eq!(got.iter().collect::<std::collections::HashSet<_>>().len(), 40);
            let early = got[..25].iter().filter(|i| **i <= 10).count();
            assert!(early <= 2, "{got:?}");
            let twins = got.windows(2).filter(|w| hint(w[0]).artist == hint(w[1]).artist).count();
            assert!(twins <= 2, "{got:?}");
        }
    }

    #[test]
    fn shuffle_repeat_never_plays_the_same_twice_in_a_row() {
        let mut q = queue(4);
        q.repeat = Repeat::All;
        q.set_shuffle(true);
        let mut last = q.current;
        for _ in 0..200 {
            let t = q.next(true);
            assert!(t.is_some() && t != last);
            last = t;
        }
    }

    #[test]
    fn removed_tracks_leave_the_queue_without_losing_the_place() {
        let mut q = queue(5);
        q.next(false);
        q.next(false); // tocando a 3
        q.enqueue(&[2, 5]);
        q.retain(|t| t != 2 && t != 4);
        assert_eq!(q.user, [5]);
        assert_eq!(q.context, [1, 3, 5]);
        assert_eq!(q.upcoming(), [5]);
        assert_eq!(q.prev(), Some(1));
        // A própria faixa atual some: segue da vizinha.
        let mut q = queue(3);
        q.next(false);
        q.retain(|t| t != 2);
        assert_eq!(q.next(false), Some(3));
    }

    #[test]
    fn restore_keeps_place_and_manual_queue() {
        let mut q = PlayQueue::new(7);
        q.restore(Some(90), vec![1, 2, 3], 1, "x", vec![8]);
        assert_eq!(q.context_index(), 1);
        assert_eq!((q.next(false), q.next(false)), (Some(8), Some(3)));
        let mut q = PlayQueue::new(7);
        q.restore(Some(2), vec![1, 2, 3], -1, "x", vec![]);
        assert_eq!(q.next(false), Some(3), "índice perdido cai na busca pela faixa");
    }

    #[test]
    fn peek_tells_what_comes_next_even_across_a_reshuffle() {
        let mut q = queue(5);
        q.repeat = Repeat::All;
        q.set_shuffle(true);
        for _ in 0..40 {
            let seen = q.peek();
            assert_eq!(q.next(true), seen);
        }
        q.enqueue(&[90]);
        assert_eq!(q.peek(), Some(90));
        assert_eq!(q.user, [90], "olhar não tira da fila");
    }

    #[test]
    fn single_and_empty_contexts_do_not_panic() {
        let mut q = PlayQueue::new(1);
        assert_eq!((q.next(false), q.prev(), q.play_all(vec![], "")), (None, None, None));
        q.repeat = Repeat::All;
        q.shuffle = true;
        assert_eq!(q.play_all(vec![5], ""), Some(5));
        assert_eq!(q.next(true), Some(5));
        assert_eq!(q.jump_upcoming(3), None);
    }
}
