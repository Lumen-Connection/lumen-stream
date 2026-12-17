use std::path::{Path, PathBuf};

/// Diretório de dados do app em AppData (config, banco, libs, thumbs, log).
///
/// Migra automaticamente a pasta antiga "LumenDownloader" para "LumenStream"
/// na primeira chamada (rebrand). É idempotente e best-effort: se o rename
/// falhar, cai de volta no nome antigo — nunca perde dados nem começa do zero.
///
/// `LUMEN_DATA_DIR` troca a pasta inteira: serve para testar o app sem tocar nos
/// dados de verdade, e para quem quer os dados em outro disco.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = override_dir() {
        return dir;
    }
    in_base(dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
}

fn in_base(base: PathBuf) -> PathBuf {
    let new = base.join("LumenStream");
    let old = base.join("LumenDownloader");
    if new.exists() {
        new
    } else if old.exists() {
        match std::fs::rename(&old, &new) {
            Ok(_) => new,
            Err(_) => old,
        }
    } else {
        new
    }
}

/// Grava `bytes` em `dest` por inteiro ou não grava.
///
/// O `sync_all` antes do rename é essencial: sem ele, se o PC desliga logo depois,
/// o nome novo já está no disco mas o conteúdo não, e o arquivo fica do tamanho
/// certo cheio de zeros.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = dest.with_file_name(name);
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, dest)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

pub fn override_dir() -> Option<PathBuf> {
    // Nenhum teste pode encostar nos dados de quem está rodando o `cargo test`.
    #[cfg(test)]
    return Some(std::env::temp_dir().join(format!("lumen-test-{}", std::process::id())));
    #[cfg(not(test))]
    std::env::var_os("LUMEN_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_the_old_folder_once_and_keeps_its_contents() {
        let base = tempfile::tempdir().unwrap();
        let old = base.path().join("LumenDownloader");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("lumen.db"), "x").unwrap();
        let d = in_base(base.path().to_path_buf());
        assert_eq!(d, base.path().join("LumenStream"));
        assert!(d.join("lumen.db").exists() && !old.exists());
        assert_eq!(in_base(base.path().to_path_buf()), d);
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.bin");
        write_atomic(&f, b"um").unwrap();
        write_atomic(&f, b"dois").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"dois");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
        assert!(write_atomic(&d.path().join("nao/existe"), b"x").is_err());
    }

    #[test]
    fn tests_never_use_the_real_folder() {
        assert!(data_dir().starts_with(std::env::temp_dir()));
    }
}
