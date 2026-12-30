//! Capas: lidas do arquivo de áudio em segundo plano e guardadas como textura.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use egui::{Color32, ColorImage, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use lofty::picture::PictureType;
use lofty::prelude::TaggedFileExt;

/// Lado das capas em listas e na tela cheia.
const SMALL: u32 = 256;
const LARGE: u32 = 900;
/// Texturas pequenas guardadas (~65 MB no pior caso). Passou disso, sai a que há
/// mais tempo não aparece.
const KEEP: usize = 260;
const WORKERS: usize = 2;

/// De onde vem a capa.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    /// Arte embutida numa música, ou a imagem da pasta dela.
    Track(String),
    /// Arquivo de imagem (capa escolhida para uma playlist).
    Image(String),
}

#[derive(Clone)]
pub struct Cover {
    pub tex: TextureHandle,
    /// Cor viva da capa, para o destaque acompanhar a música.
    pub accent: Option<Color32>,
}

#[derive(Clone)]
pub struct BigCover {
    pub art: TextureHandle,
    /// Versão bem borrada, para o fundo.
    pub blur: TextureHandle,
}

struct Slot {
    /// `None`: ainda carregando, ou não existe capa.
    cover: Option<Cover>,
    seen: u64,
}

struct Decoded {
    art: Art,
    large: bool,
    image: Option<(ColorImage, Option<Color32>, Option<ColorImage>)>,
}

#[derive(Default)]
struct Jobs {
    pending: Vec<(Art, bool)>,
    closed: bool,
}

pub struct Covers {
    small: HashMap<Art, Slot>,
    inflight: HashSet<(Art, bool)>,
    /// As últimas, da mais antiga para a mais nova: a da página e a da música tocando.
    big: Vec<(Art, Option<BigCover>)>,
    gradients: HashMap<(Color32, Color32), TextureHandle>,
    jobs: Arc<(Mutex<Jobs>, Condvar)>,
    done: Arc<Mutex<Vec<Decoded>>>,
    clock: u64,
}

impl Covers {
    pub fn new(ctx: &egui::Context) -> Self {
        let jobs: Arc<(Mutex<Jobs>, Condvar)> = Arc::default();
        let done: Arc<Mutex<Vec<Decoded>>> = Arc::default();
        for _ in 0..WORKERS {
            let (jobs, done, ctx) = (jobs.clone(), done.clone(), ctx.clone());
            std::thread::spawn(move || {
                while let Some((art, large)) = take(&jobs) {
                    let image = decode(&art, large);
                    done.lock().unwrap().push(Decoded { art, large, image });
                    ctx.request_repaint();
                }
            });
        }
        Covers {
            small: HashMap::new(),
            inflight: HashSet::new(),
            big: Vec::new(),
            gradients: HashMap::new(),
            jobs,
            done,
            clock: 0,
        }
    }

    /// Uma vez por quadro: sobe para a placa de vídeo o que ficou pronto.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.clock += 1;
        let ready = std::mem::take(&mut *self.done.lock().unwrap());
        for d in ready {
            self.inflight.remove(&(d.art.clone(), d.large));
            let load = |img: ColorImage, name: &str| ctx.load_texture(name, img, TextureOptions::LINEAR);
            if d.large {
                // A música pode ter mudado enquanto esta capa era lida.
                if let Some((_, slot)) = self.big.iter_mut().find(|(art, _)| *art == d.art) {
                    *slot = d.image.and_then(|(img, _, blur)| {
                        Some(BigCover { art: load(img, "capa"), blur: load(blur?, "fundo") })
                    });
                }
            } else {
                let cover = d.image.map(|(img, accent, _)| Cover { tex: load(img, "capa"), accent });
                self.small.insert(d.art, Slot { cover, seen: self.clock });
            }
        }
        if self.small.len() > KEEP {
            let mut ages: Vec<u64> = self.small.values().map(|s| s.seen).collect();
            ages.sort_unstable();
            let cut = ages[ages.len() - KEEP];
            // Só quem não está na tela agora: descartar o visível causaria piscar.
            let now = self.clock;
            self.small.retain(|_, s| s.seen >= cut || s.seen + 2 >= now);
        }
    }

    /// Capa pequena; `None` enquanto carrega ou se a faixa não tem.
    pub fn get(&mut self, art: &Art) -> Option<Cover> {
        if let Some(slot) = self.small.get_mut(art) {
            slot.seen = self.clock;
            return slot.cover.clone();
        }
        self.request(art, false);
        None
    }

    /// Cor viva da capa. `None`: ainda carregando. `Some(None)`: não há, ou a capa é
    /// em preto e branco.
    pub fn tone(&mut self, art: &Art) -> Option<Option<Color32>> {
        let cover = self.get(art);
        self.small.contains_key(art).then(|| cover.and_then(|c| c.accent))
    }

    /// Já se sabe que essa música não tem capa. Pede a leitura, se ainda não houve.
    pub fn absent(&mut self, art: &Art) -> bool {
        self.get(art).is_none() && self.small.contains_key(art)
    }

    /// Capa grande. Guarda as duas últimas, que é o que uma tela mostra de uma vez.
    pub fn big(&mut self, art: &Art) -> Option<BigCover> {
        if let Some((_, cover)) = self.big.iter().find(|(have, _)| have == art) {
            return cover.clone();
        }
        if self.big.len() >= 2 {
            self.big.remove(0);
        }
        self.big.push((art.clone(), None));
        self.request(art, true);
        None
    }

    /// Degradê diagonal para quem não tem capa. Uma textura 2×2 esticada pela placa
    /// de vídeo, que assim também ganha cantos arredondados.
    pub fn gradient(&mut self, ctx: &egui::Context, (a, b): (Color32, Color32)) -> egui::TextureId {
        self.gradients
            .entry((a, b))
            .or_insert_with(|| {
                let mid = crate::ui::palettes::mix(a, b, 0.5);
                let img = ColorImage::new([2, 2], vec![a, mid, mid, b]);
                ctx.load_texture("degradê", img, TextureOptions::LINEAR)
            })
            .id()
    }

    /// Esquece uma capa (a tag ou a imagem mudou).
    pub fn forget(&mut self, art: &Art) {
        self.small.remove(art);
        self.big.retain(|(a, _)| a != art);
    }

    fn request(&mut self, art: &Art, large: bool) {
        if self.inflight.insert((art.clone(), large)) {
            let (lock, cv) = &*self.jobs;
            lock.lock().unwrap().pending.push((art.clone(), large));
            cv.notify_one();
        }
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        self.jobs.0.lock().unwrap().closed = true;
        self.jobs.1.notify_all();
    }
}

/// Pega o pedido mais recente: rolando a lista depressa, é o que está na tela.
fn take(jobs: &(Mutex<Jobs>, Condvar)) -> Option<(Art, bool)> {
    let mut j = jobs.0.lock().unwrap();
    loop {
        if j.closed {
            return None;
        }
        if let Some(job) = j.pending.pop() {
            return Some(job);
        }
        j = jobs.1.wait(j).unwrap();
    }
}

fn decode(art: &Art, large: bool) -> Option<(ColorImage, Option<Color32>, Option<ColorImage>)> {
    let bytes = read_art(art)?;
    let img = image::load_from_memory(&bytes).ok()?;
    // Quadrada pelo centro: miniaturas do YouTube vêm em 16:9.
    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let target = side.min(if large { LARGE } else { SMALL });
    let filter = if large { FilterType::CatmullRom } else { FilterType::Triangle };
    let rgba = img.resize_exact(target, target, filter).to_rgba8();
    let color = to_color_image(&rgba);
    if large {
        let tiny = image::imageops::resize(&rgba, 40, 40, FilterType::Triangle);
        let blur = image::imageops::blur(&tiny, 4.0);
        return Some((color, None, Some(to_color_image(&blur))));
    }
    let tiny = image::imageops::resize(&rgba, 32, 32, FilterType::Triangle);
    let accent = crate::ui::palettes::vibrant(to_color_image(&tiny).pixels());
    Some((color, accent, None))
}

fn to_color_image(img: &image::RgbaImage) -> ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, img)
}

/// Capa que o app guarda para uma música cujo arquivo não aceita uma (WebM, por
/// exemplo). Vale sobre a do arquivo; vazia quer dizer "sem capa".
pub fn own_cover(track: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    let name: String = Sha256::digest(track.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
    crate::paths::data_dir().join("covers").join(format!("{name}.jpg"))
}

pub fn read_art(art: &Art) -> Option<Vec<u8>> {
    match art {
        Art::Image(p) => std::fs::read(p).ok(),
        Art::Track(p) => {
            if let Ok(own) = std::fs::read(own_cover(p)) {
                return (!own.is_empty()).then_some(own);
            }
            let path = Path::new(p);
            embedded(path).or_else(|| std::fs::read(folder_image(path)?).ok())
        }
    }
}

pub fn embedded(path: &Path) -> Option<Vec<u8>> {
    if let Some(ape) = crate::download::engine::ape_cover(&path.to_string_lossy()) {
        return Some(ape);
    }
    let file = lofty::read_from_path(path).ok()?;
    let pics: Vec<_> = file.tags().iter().flat_map(|t| t.pictures()).collect();
    pics.iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or(pics.first())
        .map(|p| p.data().to_vec())
}

/// `cover.jpg` e parentes, ao lado da música.
fn folder_image(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    ["cover", "folder", "front", "capa"]
        .iter()
        .flat_map(|n| ["jpg", "jpeg", "png", "webp"].map(|e| dir.join(format!("{n}.{e}"))))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_square_with_accent_and_blur() {
        let dir = tempfile::tempdir().unwrap();
        let cover = dir.path().join("cover.png");
        // 16:9, vermelho no centro e azul nas bordas que o recorte descarta.
        image::RgbImage::from_fn(160, 90, |x, _| {
            if (40..120).contains(&x) { image::Rgb([220, 30, 40]) } else { image::Rgb([0, 0, 255]) }
        })
        .save(&cover)
        .unwrap();
        // A música não tem arte embutida: vale a imagem da pasta.
        let art = Art::Track(dir.path().join("a.mp3").to_string_lossy().into_owned());
        let (img, accent, blur) = decode(&art, false).unwrap();
        assert_eq!(img.resolution(), [90, 90], "quadrada e sem ampliar");
        assert!(blur.is_none());
        let a = accent.unwrap();
        assert!(a.r() > a.b(), "cor do centro: {a:?}");
        assert!(decode(&Art::Image(cover.to_string_lossy().into_owned()), true).unwrap().2.is_some());
    }

    #[test]
    fn missing_or_broken_art_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("x.png");
        std::fs::write(&bad, "lixo").unwrap();
        assert!(decode(&Art::Image(bad.to_string_lossy().into_owned()), false).is_none());
        assert!(decode(&Art::Track("nada/aqui.mp3".into()), false).is_none());
    }
}
