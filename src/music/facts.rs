//! O que se sabe de cada música além das etiquetas: som (BPM, tom, energia,
//! silêncios), arquivo (formato, taxa, capa), letra guardada e créditos.
//!
//! O arquivo é olhado sozinho, porque é rápido. O som leva uns segundos por música
//! e só é medido quando a pessoa pede.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use lofty::file::{AudioFile, TaggedFileExt};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::analysis::Sound;
use super::library::{Library, bump, now_ms};
use super::import::fold;
use super::{covers, scan};

/// Muda quando alguma letra muda: o índice da busca é refeito só então.
static LYRICS: AtomicU64 = AtomicU64::new(1);

pub fn lyrics_epoch() -> u64 {
    LYRICS.load(Ordering::Acquire)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub sound: Sound,
    pub key_by_hand: bool,
    pub codec: String,
    pub kbps: i64,
    pub sample_rate: i64,
    pub bits: i64,
    pub has_cover: bool,
    /// O som deste arquivo já foi medido.
    pub measured: bool,
    /// Tentou-se medir e o arquivo não abriu.
    pub unreadable: bool,
    /// O arquivo já foi olhado: só então "sem capa" quer dizer sem capa.
    pub seen: bool,
}

/// Uma pessoa e o que ela fez na música.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    pub role: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    pub body: String,
    pub origin: String,
    pub translation: String,
}

/// Muda quando o arquivo muda.
fn stamp(path: &str) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}:{at}", m.len()))
}

/// O que o arquivo diz de si, sem decodificar.
fn look(path: &str) -> Facts {
    let mut f = Facts { seen: true, ..Default::default() };
    let p = Path::new(path);
    if let Ok(file) = lofty::read_from_path(p) {
        let q = file.properties();
        f.kbps = q.audio_bitrate().or(q.overall_bitrate()).unwrap_or(0) as i64;
        f.sample_rate = q.sample_rate().unwrap_or(0) as i64;
        f.bits = q.bit_depth().unwrap_or(0) as i64;
        f.codec = format!("{:?}", file.file_type());
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    // O nome do tipo é o do recipiente; o da extensão é o que a pessoa conhece.
    f.codec = match (f.codec.as_str(), ext.as_str()) {
        ("Opus", _) => "Opus".into(),
        ("Vorbis", _) => "Vorbis".into(),
        ("Mpeg", _) => "MP3".into(),
        ("Mp4", _) => if f.bits > 0 { "ALAC".into() } else { "AAC".into() },
        ("", "webm") => "Opus/WebM".into(),
        (_, e) => e.to_uppercase(),
    };
    if f.kbps == 0 {
        // WebM e parecidos: a média, pelo tamanho, quem chama completa.
        f.kbps = -1;
    }
    f.has_cover = covers::read_art(&covers::Art::Track(path.to_string())).is_some();
    f
}

impl Library {
    pub fn facts(&self) -> HashMap<i64, Facts> {
        let sql = "SELECT track_id, bpm, song_key, key_by_hand, energy, start_ms, end_ms, cutoff_hz, codec, kbps, \
                   sample_rate, bits, has_cover, sound_stamp = 'ok', file_stamp <> '', sound_stamp = 'falhou' FROM track_facts";
        let Ok(mut stmt) = self.conn.prepare(sql) else { return HashMap::new() };
        stmt.query_map([], |r| {
            let on = |i| r.get::<_, i64>(i).map(|n| n != 0);
            let sound = Sound {
                bpm: r.get::<_, f64>(1)? as f32,
                key: r.get(2)?,
                energy: r.get(4)?,
                start_ms: r.get(5)?,
                end_ms: r.get(6)?,
                cutoff_hz: r.get(7)?,
            };
            let f = Facts {
                sound,
                key_by_hand: on(3)?,
                codec: r.get(8)?,
                kbps: r.get(9)?,
                sample_rate: r.get(10)?,
                bits: r.get(11)?,
                has_cover: on(12)?,
                measured: on(13)?,
                seen: on(14)?,
                unreadable: on(15)?,
            };
            Ok((r.get(0)?, f))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Olha os arquivos novos ou mudados: formato, capa e letra. Devolve quantos.
    pub fn look_at_files(&self) -> usize {
        let known: HashMap<i64, String> = self
            .conn
            .prepare("SELECT f.track_id, f.file_stamp FROM track_facts f")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default();
        let mut n = 0;
        for t in self.tracks().iter().filter(|t| !t.missing) {
            let Some(now) = stamp(&t.path) else { continue };
            if known.get(&t.id) == Some(&now) {
                continue;
            }
            let mut f = look(&t.path);
            if f.kbps < 0 {
                let bytes = now.split(':').next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                f.kbps = if t.duration_ms > 0 { bytes * 8 / t.duration_ms } else { 0 };
            }
            let done = self.conn.execute(
                "INSERT INTO track_facts (track_id, codec, kbps, sample_rate, bits, has_cover, file_stamp) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(track_id) DO UPDATE SET codec = ?2, kbps = ?3, \
                 sample_rate = ?4, bits = ?5, has_cover = ?6, file_stamp = ?7",
                params![t.id, f.codec, f.kbps, f.sample_rate, f.bits, f.has_cover as i64, now],
            );
            if done.is_ok() {
                self.keep_file_lyrics(t.id, scan::read_lyrics(Path::new(&t.path)).as_deref());
                n += 1;
            }
            // De tempos em tempos a tela alcança; no fim, também.
            if n % 50 == 49 {
                bump();
            }
        }
        if n > 0 {
            bump();
        }
        n
    }

    /// Músicas cujo som ainda não foi medido. Regravar as etiquetas muda o arquivo,
    /// mas não o som: medida uma vez, fica.
    pub fn unmeasured(&self) -> Vec<(i64, String)> {
        self.conn
            .prepare(
                "SELECT t.id, t.file_path FROM tracks t LEFT JOIN track_facts f ON f.track_id = t.id \
                 WHERE t.missing = 0 AND COALESCE(f.sound_stamp, '') = '' ORDER BY t.play_count DESC, t.id DESC",
            )
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    /// Guarda a medida. `None` = não deu para ler: não tenta de novo a cada abertura.
    /// O tom corrigido à mão e o BPM já escrito na etiqueta não são trocados.
    pub fn set_sound(&self, id: i64, s: Option<&Sound>) {
        let done = if s.is_some() { "ok" } else { "falhou" };
        let s = s.cloned().unwrap_or_default();
        self.conn
            .execute(
                "INSERT INTO track_facts (track_id, bpm, song_key, energy, start_ms, end_ms, cutoff_hz, sound_stamp) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(track_id) DO UPDATE SET bpm = ?2, \
                 song_key = CASE WHEN key_by_hand THEN song_key ELSE ?3 END, \
                 energy = ?4, start_ms = ?5, end_ms = ?6, cutoff_hz = ?7, sound_stamp = ?8",
                params![id, s.bpm as f64, s.key, s.energy, s.start_ms, s.end_ms, s.cutoff_hz, done],
            )
            .ok();
        if s.bpm > 0.0 {
            self.conn
                .execute("UPDATE tracks SET bpm = ?1 WHERE id = ?2 AND bpm = 0", params![s.bpm.round() as i64, id])
                .ok();
        }
    }

    /// Correção da pessoa. Vazio volta ao tom medido na próxima análise.
    pub fn set_key(&self, id: i64, key: &str) {
        self.write(
            "INSERT INTO track_facts (track_id, song_key, key_by_hand) VALUES (?1, ?2, ?3) \
             ON CONFLICT(track_id) DO UPDATE SET song_key = ?2, key_by_hand = ?3",
            params![id, key, !key.is_empty() as i64],
        );
    }

    pub fn set_bpm(&self, id: i64, bpm: i64) {
        self.write("UPDATE tracks SET bpm = ?1 WHERE id = ?2", [bpm, id]);
    }

    /// A capa mudou sem o arquivo mudar (fica guardada no app).
    pub fn forget_file_look(&self, path: &str) {
        let sql = "UPDATE track_facts SET file_stamp = '' WHERE track_id IN (SELECT id FROM tracks WHERE file_path = ?1)";
        self.conn.execute(sql, [path]).ok();
    }

    // ------------------------------------------------------------- letras

    /// A do arquivo vale mais que a achada na internet; sem ela, a achada fica.
    pub fn keep_file_lyrics(&self, id: i64, body: Option<&str>) {
        let sql = "INSERT INTO lyrics (track_id, body, origin) VALUES (?1, ?2, ?3) \
                   ON CONFLICT(track_id) DO UPDATE SET body = ?2, origin = ?3 \
                   WHERE (body <> ?2 OR origin <> ?3) AND (?3 = 'file' OR origin = 'file')";
        let origin = if body.is_some() { "file" } else { "none" };
        if self.conn.execute(sql, params![id, body.unwrap_or_default(), origin]).unwrap_or(0) > 0 {
            LYRICS.fetch_add(1, Ordering::Release);
        }
    }

    /// Resposta do LRCLIB; `None` = perguntado, e não havia.
    pub fn keep_net_lyrics(&self, id: i64, body: Option<&str>) {
        let sql = "INSERT INTO lyrics (track_id, body, origin, asked_at) VALUES (?1, ?2, ?3, ?4) \
                   ON CONFLICT(track_id) DO UPDATE SET asked_at = ?4, \
                   body = CASE WHEN origin = 'file' OR ?2 = '' THEN body ELSE ?2 END, \
                   origin = CASE WHEN origin = 'file' OR ?2 = '' THEN origin ELSE ?3 END";
        let origin = if body.is_some() { "net" } else { "none" };
        self.write(sql, params![id, body.unwrap_or_default(), origin, now_ms()]);
        LYRICS.fetch_add(1, Ordering::Release);
    }

    pub fn drop_net_lyrics(&self, id: i64) {
        self.write("UPDATE lyrics SET body = '', origin = 'none' WHERE track_id = ?1 AND origin = 'net'", [id]);
        LYRICS.fetch_add(1, Ordering::Release);
    }

    pub fn set_translation(&self, id: i64, text: &str) {
        self.write(
            "INSERT INTO lyrics (track_id, translation) VALUES (?1, ?2) ON CONFLICT(track_id) DO UPDATE SET translation = ?2",
            params![id, text.trim()],
        );
    }

    pub fn stored_lyrics(&self, id: i64) -> Stored {
        self.conn
            .query_row("SELECT body, origin, translation FROM lyrics WHERE track_id = ?1", [id], |r| {
                Ok(Stored { body: r.get(0)?, origin: r.get(1)?, translation: r.get(2)? })
            })
            .unwrap_or_default()
    }

    /// Todas as letras, para a busca.
    pub fn all_lyrics(&self) -> Vec<(i64, String)> {
        self.conn
            .prepare("SELECT track_id, body FROM lyrics WHERE body <> ''")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()))
            .unwrap_or_default()
    }

    /// Sem letra, e que ninguém perguntou nos últimos 30 dias.
    pub fn without_lyrics(&self) -> Vec<i64> {
        self.conn
            .prepare(
                "SELECT t.id FROM tracks t LEFT JOIN lyrics l ON l.track_id = t.id \
                 WHERE t.missing = 0 AND COALESCE(l.body, '') = '' AND COALESCE(l.asked_at, 0) < ?1 \
                 ORDER BY t.play_count DESC, t.id DESC",
            )
            .and_then(|mut s| {
                s.query_map([now_ms() - 30 * 24 * 60 * 60 * 1000], |r| r.get(0)).map(|r| r.flatten().collect())
            })
            .unwrap_or_default()
    }

    // ----------------------------------------------------------- créditos

    pub fn set_credits(&self, id: i64, mbid: &str, list: &[Credit]) {
        let body = serde_json::to_string(list).unwrap_or_default();
        self.write("INSERT OR REPLACE INTO credits (track_id, mbid, body) VALUES (?1, ?2, ?3)", params![id, mbid, body]);
    }

    pub fn credits(&self, id: i64) -> Vec<Credit> {
        self.conn
            .query_row("SELECT body FROM credits WHERE track_id = ?1", [id], |r| r.get::<_, String>(0))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
}

/// As letras prontas para procurar um trecho.
#[derive(Default)]
pub struct LyricIndex {
    /// Música, letra inteira sem acentos numa linha só, e onde começa cada verso nela.
    songs: Vec<(i64, String, Vec<(usize, scan::LyricLine)>)>,
}

/// Trecho curto demais casa com tudo.
const MIN_QUERY: usize = 5;

impl LyricIndex {
    pub fn ids(&self) -> std::collections::HashSet<i64> {
        self.songs.iter().map(|s| s.0).collect()
    }

    pub fn build(all: Vec<(i64, String)>) -> Self {
        let one = |(id, body): (i64, String)| {
            let mut flat = String::new();
            let mut starts = Vec::new();
            for l in scan::parse_lyrics(&body) {
                let f = fold(&l.text);
                if f.is_empty() {
                    continue;
                }
                if !flat.is_empty() {
                    flat.push(' ');
                }
                starts.push((flat.len(), l));
                flat += &f;
            }
            (id, flat, starts)
        };
        LyricIndex { songs: all.into_iter().map(one).collect() }
    }

    /// Músicas que cantam o trecho, com o verso. A busca pode atravessar versos.
    pub fn find(&self, query: &str, max: usize) -> Vec<(i64, scan::LyricLine)> {
        let q = fold(query);
        if q.len() < MIN_QUERY || !q.contains(' ') && q.len() < 7 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (id, flat, starts) in &self.songs {
            // Só no começo de palavra: "amor" não é "clamor".
            let hit = flat.match_indices(&q).map(|x| x.0).find(|at| *at == 0 || flat.as_bytes()[at - 1] == b' ');
            let Some(at) = hit else { continue };
            if let Some((_, l)) = starts.iter().rev().find(|(s, _)| *s <= at) {
                out.push((*id, l.clone()));
            }
            if out.len() == max {
                break;
            }
        }
        out
    }
}

/// Um verso traduzido para cada verso da letra: os dois lados andam juntos, pulando
/// as linhas em branco. Sobrando ou faltando versos, o resto fica vazio.
pub fn align_translation(lines: &[scan::LyricLine], translation: &str) -> Vec<String> {
    let mut other = scan::parse_lyrics(translation).into_iter().map(|l| l.text).filter(|t| !t.trim().is_empty());
    lines.iter().map(|l| if l.text.trim().is_empty() { String::new() } else { other.next().unwrap_or_default() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    fn one() -> (Library, i64) {
        let lib = Library::in_memory();
        let t = NewTrack { title: "a".into(), path: "/m/a".into(), ..Default::default() };
        let id = lib.add_track(&t).unwrap().0;
        (lib, id)
    }

    #[test]
    fn a_key_fixed_by_hand_survives_a_new_measure() {
        let (lib, id) = one();
        assert_eq!(lib.unmeasured().len(), 1);
        lib.set_key(id, "8A");
        lib.set_sound(id, Some(&Sound { bpm: 120.4, key: "3B".into(), energy: 50, ..Default::default() }));
        let f = &lib.facts()[&id];
        assert_eq!((f.sound.key.as_str(), f.sound.energy, f.key_by_hand, f.measured), ("8A", 50, true, true));
        assert_eq!(lib.tracks()[0].bpm, 120);
        assert!(lib.unmeasured().is_empty());
        lib.set_bpm(id, 60);
        lib.set_sound(id, Some(&Sound { bpm: 120.4, ..Default::default() }));
        assert_eq!(lib.tracks()[0].bpm, 60, "o BPM escolhido não é trocado");
    }

    #[test]
    fn unreadable_songs_are_not_measured_forever() {
        let (lib, id) = one();
        lib.set_sound(id, None);
        assert!(lib.unmeasured().is_empty() && lib.facts()[&id].unreadable && !lib.facts()[&id].measured);
    }

    #[test]
    fn lyrics_from_the_file_win_and_the_found_ones_stay() {
        let (lib, id) = one();
        assert_eq!(lib.without_lyrics(), [id]);
        lib.keep_net_lyrics(id, Some("da rede"));
        lib.keep_file_lyrics(id, None);
        assert_eq!(lib.stored_lyrics(id).body, "da rede", "sem letra no arquivo, a achada fica");
        lib.set_translation(id, "from the net");
        lib.keep_file_lyrics(id, Some("do arquivo"));
        lib.keep_net_lyrics(id, Some("outra"));
        let s = lib.stored_lyrics(id);
        assert_eq!((s.body.as_str(), s.origin.as_str(), s.translation.as_str()), ("do arquivo", "file", "from the net"));
        lib.keep_file_lyrics(id, None);
        assert_eq!(lib.stored_lyrics(id).body, "", "tirada do arquivo, some daqui");
    }

    #[test]
    fn a_piece_of_the_lyrics_finds_the_song_and_the_line() {
        let ix = LyricIndex::build(vec![
            (1, "[00:10.00]Olhos de ressaca\n[00:12.50]Coração na mão\n[00:15.00]Vou embora".into()),
            (2, "Clamor de mim".into()),
        ]);
        let hit = |q: &str| ix.find(q, 5).into_iter().map(|(i, l)| (i, l.at_ms, l.text)).collect::<Vec<_>>();
        assert_eq!(hit("CORACAO na mao"), [(1, Some(12_500), "Coração na mão".to_string())]);
        assert_eq!(hit("na mão vou")[0].1, Some(12_500), "atravessa versos");
        assert!(hit("amor de mim").is_empty() && hit("mao").is_empty());
    }

    #[test]
    fn translations_follow_the_lines_and_skip_blanks() {
        let l = scan::parse_lyrics("um\n\ndois\ntrês");
        assert_eq!(align_translation(&l, "one\ntwo\n"), ["one", "", "two", ""]);
        assert_eq!(align_translation(&l, "[00:01.00]one\n[00:02.00]two\n[00:03.00]three")[3], "three");
    }

    #[test]
    fn asking_and_not_finding_is_remembered() {
        let (lib, id) = one();
        lib.keep_net_lyrics(id, None);
        assert!(lib.without_lyrics().is_empty());
        assert_eq!(lib.stored_lyrics(id).origin, "none");
    }

    #[test]
    fn folders_hold_playlists_and_let_them_go() {
        let (lib, _) = one();
        let p = lib.create_playlist("P").unwrap();
        let f = lib.create_folder(" Viagem ");
        lib.move_to_folder(p, f);
        assert_eq!((lib.playlists()[0].folder, lib.folders()[0].name.as_str()), (f, "Viagem"));
        lib.delete_folder(f);
        assert!(lib.folders().is_empty() && lib.playlists()[0].folder == 0);
    }
}
