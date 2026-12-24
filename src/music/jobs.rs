//! Trabalhos longos sobre a biblioteca: medir o som, buscar letras e completar
//! dados. Cada um numa thread própria, uma música por vez, e param quando se pede.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::library::{Library, Track, bump};
use super::online::{Fail, Found, Online, fingerprint};
use super::{analysis, scan};

/// Andamento de um trabalho, lido pela tela.
#[derive(Default)]
pub struct Progress {
    running: AtomicBool,
    stop: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    /// Quantas deram resultado.
    hits: AtomicUsize,
    fail: Mutex<Option<Fail>>,
    /// Terminou e ninguém avisou ainda: um trabalho curto cabe entre dois quadros.
    unread: AtomicBool,
}

impl Progress {
    pub fn now(&self) -> Option<(usize, usize)> {
        self.running.load(Ordering::Acquire).then(|| (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed)))
    }

    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn unread(&self) -> bool {
        self.unread.load(Ordering::Acquire)
    }

    pub fn read(&self) {
        self.unread.store(false, Ordering::Release);
    }

    pub fn take_fail(&self) -> Option<Fail> {
        self.fail.lock().unwrap().take()
    }

    fn begin(&self, total: usize) -> bool {
        if self.running.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.stop.store(false, Ordering::Release);
        self.done.store(0, Ordering::Relaxed);
        self.hits.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        *self.fail.lock().unwrap() = None;
        true
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn step(&self, hit: bool) {
        self.done.fetch_add(1, Ordering::Relaxed);
        self.hits.fetch_add(usize::from(hit), Ordering::Relaxed);
    }
}

/// Solta o trabalho mesmo se a thread cair no meio.
struct Running(Arc<Progress>, egui::Context);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.unread.store(true, Ordering::Release);
        self.0.running.store(false, Ordering::Release);
        self.1.request_repaint();
    }
}

/// O que se achou para uma música, à espera da pessoa.
#[derive(Clone, Debug)]
pub struct Suggestion {
    pub track: Track,
    pub found: Found,
    pub on: bool,
}

#[derive(Default)]
pub struct Jobs {
    pub look: Arc<Progress>,
    pub sound: Arc<Progress>,
    pub lyrics: Arc<Progress>,
    pub info: Arc<Progress>,
    pub suggestions: Arc<Mutex<Vec<Suggestion>>>,
}

fn block<T>(work: impl Future<Output = T>) -> Option<T> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    Some(rt.block_on(work))
}

impl Jobs {
    /// Olha os arquivos novos. Rápido; roda sempre que a biblioteca muda.
    pub fn look(&self, db: &Path, ctx: &egui::Context) {
        if !self.look.begin(0) {
            return;
        }
        let (run, db) = (Running(self.look.clone(), ctx.clone()), db.to_path_buf());
        std::thread::spawn(move || {
            let _run = run;
            if let Ok(lib) = Library::open(&db) {
                lib.look_at_files();
            }
        });
    }

    /// Mede o som do que falta, da mais ouvida para a menos.
    pub fn measure(&self, db: &Path, ffmpeg: PathBuf, ctx: &egui::Context) {
        if !self.sound.begin(0) {
            return;
        }
        let (run, db, ctx) = (Running(self.sound.clone(), ctx.clone()), db.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let p = run.0.clone();
            let Ok(lib) = Library::open(&db) else { return };
            let todo = lib.unmeasured();
            p.total.store(todo.len(), Ordering::Relaxed);
            for (i, (id, path)) in todo.iter().enumerate() {
                if p.stopped() {
                    break;
                }
                // Disco desligado não é música ruim: fica para outra vez.
                if !Path::new(path).is_file() {
                    p.step(false);
                    continue;
                }
                let s = analysis::analyze(&ffmpeg, Path::new(path));
                lib.set_sound(*id, s.as_ref());
                p.step(s.is_some());
                // Reler a biblioteca a cada música pesaria à toa.
                if i % 10 == 9 {
                    bump();
                }
                ctx.request_repaint();
            }
            if !todo.is_empty() {
                bump();
            }
        });
    }

    pub fn find_lyrics(&self, db: &Path, tracks: Vec<Track>, ctx: &egui::Context) {
        if !self.lyrics.begin(tracks.len()) {
            return;
        }
        let (run, db, ctx) = (Running(self.lyrics.clone(), ctx.clone()), db.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let p = run.0.clone();
            let (Ok(lib), Ok(net)) = (Library::open(&db), Online::new()) else { return };
            for t in tracks {
                if p.stopped() {
                    break;
                }
                // Pode ter ganho uma letra desde a última olhada.
                if let Some(own) = scan::read_lyrics(Path::new(&t.path)) {
                    lib.keep_file_lyrics(t.id, Some(&own));
                    p.step(true);
                    continue;
                }
                match block(net.lyrics(&t.title, &t.artist, t.duration_ms)) {
                    Some(Ok(found)) => {
                        lib.keep_net_lyrics(t.id, found.as_deref());
                        p.step(found.is_some());
                    }
                    Some(Err(e)) => {
                        *p.fail.lock().unwrap() = Some(e);
                        break;
                    }
                    None => break,
                }
                ctx.request_repaint();
            }
        });
    }

    /// Procura os dados das músicas. Nada é gravado: o que se acha vai para
    /// `suggestions`. Com `by_sound` (ffmpeg e chave), a música é reconhecida pelo som.
    pub fn find_info(&self, tracks: Vec<Track>, by_sound: Option<(PathBuf, String)>, ctx: &egui::Context) {
        if !self.info.begin(tracks.len()) {
            return;
        }
        self.suggestions.lock().unwrap().clear();
        let (run, out, ctx) = (Running(self.info.clone(), ctx.clone()), self.suggestions.clone(), ctx.clone());
        std::thread::spawn(move || {
            let p = run.0.clone();
            let Ok(net) = Online::new() else { return };
            for t in tracks {
                if p.stopped() {
                    break;
                }
                let found = match &by_sound {
                    Some((ffmpeg, key)) => match fingerprint(ffmpeg, Path::new(&t.path), t.duration_ms) {
                        Some(print) => block(net.by_sound(key, &print, &t.title)),
                        None => Some(Ok(None)),
                    },
                    None => block(net.song(&t.title, &t.artist, t.duration_ms)),
                };
                match found {
                    Some(Ok(f)) => {
                        p.step(f.is_some());
                        if let Some(found) = f {
                            out.lock().unwrap().push(Suggestion { track: t, on: found.sure, found });
                        }
                    }
                    Some(Err(e)) => {
                        *p.fail.lock().unwrap() = Some(e);
                        break;
                    }
                    None => break,
                }
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_job_at_a_time_and_it_is_released_even_if_it_breaks() {
        let p = Arc::new(Progress::default());
        assert!(p.begin(3) && !p.begin(3));
        p.step(true);
        p.step(false);
        assert_eq!((p.now(), p.hits()), (Some((2, 3)), 1));
        let run = Running(p.clone(), egui::Context::default());
        let broken = move || {
            let _run = run;
            std::panic::resume_unwind(Box::new("caiu"));
        };
        std::thread::spawn(broken).join().unwrap_err();
        assert_eq!(p.now(), None);
        assert!(p.begin(1));
    }
}
