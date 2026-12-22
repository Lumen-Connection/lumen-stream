//! Histórico de escuta: uma linha por vez que uma música tocou, com o tempo que
//! saiu de verdade no alto-falante. É a base da retrospectiva.
//!
//! O nome vai junto na linha, então o registro continua valendo se a música sair
//! da biblioteca. Fica só neste computador.

use rusqlite::params;

use super::library::{Library, now_ms};

/// Menos que isto (um clique e já trocou) não vira registro.
const WORTH_KEEPING_MS: u64 = 1000;

/// A escuta em andamento.
#[derive(Debug)]
pub struct Listening {
    pub track: i64,
    started_at: i64,
    /// Linha no banco, depois da primeira gravação.
    row: Option<i64>,
    ms: u64,
    counted: bool,
    /// Quanto o player já tinha tocado, ao todo, na última conta.
    mark: u64,
}

impl Listening {
    pub fn new(track: i64, heard_ms: u64) -> Self {
        Listening { track, started_at: now_ms(), row: None, ms: 0, counted: false, mark: heard_ms }
    }

    /// Soma o que tocou desde a última conta. `heard_ms` só cresce e não anda em
    /// pausa, então pausar e pular para outro ponto não entram.
    pub fn hear(&mut self, heard_ms: u64) {
        self.ms += heard_ms.saturating_sub(self.mark);
        self.mark = self.mark.max(heard_ms);
    }

    /// Vale como uma reprodução.
    pub fn count(&mut self) {
        self.counted = true;
    }

    pub fn save(&mut self, lib: &Library) {
        if !self.counted && self.ms < WORTH_KEEPING_MS {
            return;
        }
        match self.row {
            Some(row) => lib.update_play(row, self.ms, self.counted),
            None => self.row = lib.add_play(self.track, self.started_at, self.ms, self.counted as i64),
        }
    }
}

impl Library {
    /// Registra uma escuta da faixa `track`. Aqui não se avisa as telas
    /// (`bump`): gravar o tempo ouvido não pode reler a biblioteca toda.
    pub fn add_play(&self, track: i64, at: i64, listened_ms: u64, plays: i64) -> Option<i64> {
        let done = self.conn.execute(
            "INSERT INTO plays (track_id, title, artist, album, played_at, listened_ms, plays) \
             SELECT id, title, artist, album, ?2, ?3, ?4 FROM tracks WHERE id = ?1",
            params![track, at, listened_ms as i64, plays],
        );
        match done {
            Ok(1) => Some(self.conn.last_insert_rowid()),
            Ok(_) => None,
            Err(e) => {
                crate::applog::error(&format!("histórico de escuta: {e}"));
                None
            }
        }
    }

    fn update_play(&self, row: i64, listened_ms: u64, counted: bool) {
        if let Err(e) = self.conn.execute(
            "UPDATE plays SET listened_ms = ?2, plays = ?3 WHERE id = ?1",
            params![row, listened_ms as i64, counted as i64],
        ) {
            crate::applog::error(&format!("histórico de escuta: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn lib() -> (Library, i64) {
        let lib = Library::in_memory();
        let t = NewTrack { title: "Um".into(), artist: "Banda".into(), path: "/m/1".into(), ..Default::default() };
        let id = lib.add_track(&t).unwrap().0;
        (lib, id)
    }

    fn rows(lib: &Library) -> Vec<(String, String, i64, i64)> {
        lib.conn
            .prepare("SELECT title, artist, listened_ms, plays FROM plays ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .flatten()
            .collect()
    }

    #[test]
    fn keeps_only_what_was_heard_in_a_single_row() {
        let (lib, id) = lib();
        let mut l = Listening::new(id, 5_000);
        l.hear(5_400);
        l.save(&lib);
        assert!(rows(&lib).is_empty(), "um clique e já trocou");
        l.hear(17_000);
        l.save(&lib);
        // Pausado: o contador do player não anda.
        l.hear(17_000);
        l.save(&lib);
        l.hear(45_000);
        l.count();
        l.save(&lib);
        assert_eq!(rows(&lib), [("Um".into(), "Banda".into(), 40_000, 1)]);
    }

    #[test]
    fn survives_the_song_leaving_the_library_and_follows_its_tags() {
        let (lib, id) = lib();
        lib.add_play(id, 1, 2_000, 1);
        lib.update_tags("/m/1", "Novo nome", "Banda", "");
        lib.remove_track(id);
        assert_eq!(rows(&lib), [("Novo nome".into(), "Banda".into(), 2_000, 1)]);
        assert_eq!(lib.add_play(id, 2, 2_000, 1), None, "faixa que não existe não entra");
    }
}
