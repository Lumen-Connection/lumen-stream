#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioTags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub genre: String,
    pub track: String,
    pub bpm: String,
    pub key: String,
    pub album_artist: String,
}

pub fn read_audio_tags(path: &str) -> AudioTags {
    use lofty::prelude::{Accessor, ItemKey, TaggedFileExt};
    let mut t = AudioTags::default();
    let Ok(tagged) = lofty::read_from_path(path) else {
        return t;
    };
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return t;
    };
    t.title = tag.title().map(|c| c.to_string()).unwrap_or_default();
    t.artist = tag.artist().map(|c| c.to_string()).unwrap_or_default();
    t.album = tag.album().map(|c| c.to_string()).unwrap_or_default();
    t.year = tag
        .get_string(ItemKey::Year)
        .or_else(|| tag.get_string(ItemKey::RecordingDate))
        .unwrap_or_default()
        .to_string();
    t.genre = tag.genre().map(|c| c.to_string()).unwrap_or_default();
    t.track = tag.track().map(|n| n.to_string()).unwrap_or_default();
    t.bpm = tag
        .get_string(ItemKey::IntegerBpm)
        .or_else(|| tag.get_string(ItemKey::Bpm))
        .unwrap_or_default()
        .to_string();
    t.key = tag.get_string(ItemKey::InitialKey).unwrap_or_default().to_string();
    t.album_artist = tag.get_string(ItemKey::AlbumArtist).unwrap_or_default().to_string();
    t
}

/// O que fazer com a capa ao salvar.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CoverEdit {
    #[default]
    Keep,
    /// JPEG pronto, vindo de [`cover_jpeg`].
    Set(Vec<u8>),
    Remove,
}

/// Lado maior da capa gravada: nítida em tela cheia sem pesar em cada arquivo.
const COVER_SIDE: u32 = 1200;

/// Prepara qualquer imagem para virar capa: em pé, no máximo 1200 px, JPEG.
pub fn cover_jpeg(image: &std::path::Path) -> Option<Vec<u8>> {
    use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
    let mut decoder = ImageReader::open(image).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    // Foto de celular vem deitada, com a rotação numa etiqueta.
    let turn = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turn) = turn {
        img.apply_orientation(turn);
    }
    if img.width().max(img.height()) > COVER_SIDE {
        img = img.resize(COVER_SIDE, COVER_SIDE, image::imageops::FilterType::Lanczos3);
    }
    // JPEG não tem transparência: compõe sobre branco.
    let rgba = img.to_rgba8();
    let flat = RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let over = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        Rgb([over(r), over(g), over(b)])
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90).encode_image(&flat).ok()?;
    Some(out)
}

/// Recorta o quadrado escolhido no enquadramento, em pixels da imagem preparada
/// por [`cover_jpeg`].
pub fn frame_cover(jpeg: &[u8], x: u32, y: u32, side: u32) -> Option<Vec<u8>> {
    use image::codecs::jpeg::JpegEncoder;
    let img = image::load_from_memory(jpeg).ok()?;
    let side = side.clamp(1, img.width().min(img.height()));
    let (x, y) = (x.min(img.width() - side), y.min(img.height() - side));
    let part = img.crop_imm(x, y, side, side).to_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90).encode_image(&part).ok()?;
    Some(out)
}

const APE_FRONT: &str = "Cover Art (Front)";

/// A etiqueta APE inteira, nos formatos que a usam como principal.
fn ape_tag(path: &str) -> Option<lofty::ape::ApeTag> {
    use lofty::config::ParseOptions;
    use lofty::file::{AudioFile, FileType};
    let mut f = std::fs::File::open(path).ok()?;
    let opts = ParseOptions::new();
    match FileType::from_path(path)? {
        FileType::WavPack => lofty::wavpack::WavPackFile::read_from(&mut f, opts).ok()?.ape().cloned(),
        FileType::Ape => lofty::ape::ApeFile::read_from(&mut f, opts).ok()?.ape().cloned(),
        FileType::Mpc => lofty::musepack::MpcFile::read_from(&mut f, opts).ok()?.ape().cloned(),
        _ => None,
    }
}

/// Capa de WavPack, APE e Musepack, que a leitura genérica do lofty não traz.
pub fn ape_cover(path: &str) -> Option<Vec<u8>> {
    use lofty::tag::ItemValue;
    let tag = ape_tag(path)?;
    let ItemValue::Binary(bytes) = tag.get(APE_FRONT)?.value() else { return None };
    let pic = lofty::picture::Picture::from_ape_bytes(APE_FRONT, bytes).ok()?;
    Some(pic.data().to_vec())
}

pub fn write_audio_tags(path: &str, t: &AudioTags, cover: &CoverEdit) -> Result<(), Box<dyn std::error::Error>> {
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::ape::ApeItem;
    use lofty::prelude::{Accessor, ItemKey, TagExt, TaggedFileExt};
    use lofty::tag::{ItemValue, Tag};

    /// Campo vazio apaga a etiqueta: é o que a pessoa vê na tela.
    fn text(tag: &mut Tag, key: ItemKey, value: &str) {
        if value.trim().is_empty() {
            tag.remove_key(key);
        } else {
            tag.insert_text(key, value.trim().to_string());
        }
    }

    /// Desfazer devolve a capa como era, e ela podia ser PNG.
    fn kind(bytes: &[u8]) -> MimeType {
        if bytes.starts_with(b"\x89PNG") { MimeType::Png } else { MimeType::Jpeg }
    }

    let mut tagged = lofty::read_from_path(path)?;
    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag_mut().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or("não foi possível criar a tag")?;

    if t.title.trim().is_empty() {
        tag.remove_title();
    } else {
        tag.set_title(t.title.clone());
    }
    if t.artist.trim().is_empty() {
        tag.remove_artist();
    } else {
        tag.set_artist(t.artist.clone());
    }
    if t.album.trim().is_empty() {
        tag.remove_album();
    } else {
        tag.set_album(t.album.clone());
    }
    // Cada formato guarda o ano num campo (o MP3 só aceita a data): os dois dizem a
    // mesma coisa. Uma data completa do mesmo ano fica como está.
    let date = tag.get_string(ItemKey::RecordingDate).unwrap_or_default().to_string();
    text(tag, ItemKey::Year, &t.year);
    if t.year.trim().is_empty() || !date.starts_with(t.year.trim()) {
        text(tag, ItemKey::RecordingDate, &t.year);
    }
    text(tag, ItemKey::AlbumArtist, &t.album_artist);
    if t.genre.trim().is_empty() {
        tag.remove_genre();
    } else {
        tag.set_genre(t.genre.clone());
    }
    match t.track.trim().parse::<u32>() {
        Ok(n) => tag.set_track(n),
        Err(_) if t.track.trim().is_empty() => tag.remove_track(),
        Err(_) => {}
    }
    if t.bpm.trim().is_empty() {
        tag.remove_key(ItemKey::Bpm);
    }
    text(tag, ItemKey::IntegerBpm, &t.bpm);
    text(tag, ItemKey::InitialKey, &t.key);

    // WavPack, APE e Musepack guardam a capa numa etiqueta APE que a tag genérica não
    // enxerga: salvar por ela apagaria a capa. Esses ficam para depois do save.
    let ape = tag_type == lofty::tag::TagType::Ape;
    let kept = if ape { ape_tag(path).and_then(|t| t.get(APE_FRONT).cloned()) } else { None };
    if *cover != CoverEdit::Keep && !ape {
        while tag.picture_count() > 0 {
            tag.remove_picture(0);
        }
    }
    if let (CoverEdit::Set(jpeg), false) = (cover, ape) {
        let picture = Picture::unchecked(jpeg.clone())
            .pic_type(PictureType::CoverFront)
            .mime_type(kind(jpeg))
            .build();
        tag.push_picture(picture);
    }
    tag.save_to_path(path, WriteOptions::default())?;

    if ape {
        let mut t = ape_tag(path).ok_or("não consegui reler a etiqueta APE")?;
        t.remove(APE_FRONT);
        let item = match cover {
            CoverEdit::Keep => kept,
            CoverEdit::Set(jpeg) => {
                let pic = Picture::unchecked(jpeg.clone()).pic_type(PictureType::CoverFront).mime_type(kind(jpeg)).build();
                Some(ApeItem::new(APE_FRONT.into(), ItemValue::Binary(pic.as_ape_bytes()))?)
            }
            CoverEdit::Remove => None,
        };
        if let Some(item) = item {
            t.insert(item);
        }
        t.save_to_path(path, WriteOptions::default())?;
        return Ok(());
    }

    // Um MP3 pode ter mais de um bloco de tags; a capa antiga não pode sobrar em outro.
    if *cover != CoverEdit::Keep {
        let others: Vec<_> = tagged
            .tags()
            .iter()
            .filter(|x| x.tag_type() != tag_type && x.picture_count() > 0)
            .map(|x| x.tag_type())
            .collect();
        for kind in others {
            if let Some(other) = tagged.tag_mut(kind) {
                while other.picture_count() > 0 {
                    other.remove_picture(0);
                }
                other.save_to_path(path, WriteOptions::default())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Em todo formato que a biblioteca toca e aceita etiquetas. Precisa do ffmpeg do
    /// app para criar as amostras: `cargo test -- --ignored edits_survive`.
    #[tokio::test]
    #[ignore]
    async fn edits_survive_in_every_format() {
        use crate::music::covers::{Art, read_art};
        // Como no app: um console por processo às vezes derruba o ffmpeg no meio.
        let ff = |exe: &std::path::Path| {
            let mut cmd = std::process::Command::new(exe);
            cmd.stdin(std::process::Stdio::null());
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
            cmd
        };
        let eng = crate::download::engine::DownloadEngine::new(std::env::temp_dir()).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("origem.png"); // "capa.png" contaria como capa da pasta
        image::RgbaImage::from_pixel(1600, 900, image::Rgba([200, 30, 60, 255])).save(&png).unwrap();
        let jpeg = cover_jpeg(&png).unwrap();
        assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), COVER_SIDE);

        for ext in ["mp3", "m4a", "flac", "opus", "ogg", "wav", "aiff", "aac", "wv"] {
            let file = dir.path().join(format!("a.{ext}"));
            let ok = ff(eng.ffmpeg_path())
                .args(["-loglevel", "error", "-nostdin", "-y", "-f", "lavfi", "-i", "sine=d=2", "-metadata", "title=Velho"])
                .arg(&file)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{ext}");
            let path = file.to_string_lossy().to_string();
            let art = || read_art(&Art::Track(path.clone()));
            let mut t = read_audio_tags(&path);
            t.title = "Maçã №1".into();
            t.artist = "Ação".into();
            t.album = "Disco".into();
            t.year = "1994".into();
            t.genre = "Rock".into();
            t.track = "7".into();
            t.album_artist = "Banda".into();
            write_audio_tags(&path, &t, &CoverEdit::Set(jpeg.clone())).unwrap_or_else(|e| panic!("{ext}: {e}"));
            let back = read_audio_tags(&path);
            assert_eq!((back.title.as_str(), back.artist.as_str(), back.album.as_str()), ("Maçã №1", "Ação", "Disco"), "{ext}");
            assert_eq!(art().as_deref(), Some(&jpeg[..]), "{ext}: capa");

            assert_eq!((back.year.as_str(), back.genre.as_str(), back.track.as_str(), back.album_artist.as_str()), ("1994", "Rock", "7", "Banda"), "{ext}");
            // Esvaziar um campo apaga a etiqueta.
            let blank = AudioTags { year: String::new(), track: String::new(), genre: String::new(), ..t.clone() };
            write_audio_tags(&path, &blank, &CoverEdit::Keep).unwrap();
            let back = read_audio_tags(&path);
            assert_eq!((back.year.as_str(), back.genre.as_str(), back.track.as_str(), back.title.as_str()), ("", "", "", "Maçã №1"), "{ext}: vazio");

            // Mexer só no texto preserva a capa; trocar não empilha duas; tirar, tira.
            write_audio_tags(&path, &t, &CoverEdit::Keep).unwrap();
            assert!(art().is_some(), "{ext}: capa sumiu");
            write_audio_tags(&path, &t, &CoverEdit::Set(jpeg.clone())).unwrap();
            use lofty::prelude::TaggedFileExt;
            let pics: usize = lofty::read_from_path(&file).unwrap().tags().iter().map(|t| t.pictures().len()).sum();
            let pics = pics + ape_cover(&path).is_some() as usize;
            assert_eq!(pics, 1, "{ext}");
            let plays = ff(eng.ffmpeg_path())
                .args(["-loglevel", "error", "-nostdin", "-xerror", "-i", &path, "-map", "0:a", "-f", "null", "-"])
                .output()
                .unwrap();
            assert!(plays.status.success(), "{ext}: {}", String::from_utf8_lossy(&plays.stderr));
            write_audio_tags(&path, &t, &CoverEdit::Remove).unwrap();
            assert!(art().is_none(), "{ext}: capa ficou");
        }
    }
}
