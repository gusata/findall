//! Arquivos recentes do Windows (pasta Recent): funciona sem índice nenhum.

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::files;
use crate::item::Item;
use crate::util::{fold, pretty_path};
use crate::win;

const MAX: usize = 300;

pub struct Recent {
    path: String,
    dir: bool,
    folded: String,
}

pub fn scan() -> Vec<Recent> {
    let Ok(appdata) = std::env::var("APPDATA") else { return Vec::new() };
    let Ok(dir) = std::fs::read_dir(Path::new(&appdata).join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let mut links: Vec<(u64, std::path::PathBuf)> = dir
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|e| {
            let at = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (at, e.path())
        })
        .collect();
    links.sort_by_key(|x| std::cmp::Reverse(x.0));

    let mut seen = std::collections::HashSet::new();
    links
        .into_iter()
        .take(MAX)
        .filter_map(|(_, lnk)| win::lnk_target(&lnk.to_string_lossy()))
        .filter(|target| seen.insert(target.to_lowercase()))
        .filter_map(|path| {
            let p = Path::new(&path);
            if !p.exists() {
                return None;
            }
            let name = p.file_name()?.to_string_lossy().into_owned();
            Some(Recent { dir: p.is_dir(), folded: fold(&name), path })
        })
        .collect()
}

/// Recentes cujo nome contém todas as palavras da busca, do mais recente pro mais antigo.
pub fn search(list: &[Recent], qf: &str, limit: usize) -> Vec<Item> {
    let words: Vec<&str> = qf.split_whitespace().collect();
    list.iter()
        .filter(|r| words.iter().all(|w| r.folded.contains(w)))
        .take(limit)
        .map(|r| {
            let parent = Path::new(&r.path).parent().map(|d| pretty_path(&d.to_string_lossy())).unwrap_or_default();
            files::item(&r.path, r.dir).sub(format!("Recente · {parent}"))
        })
        .collect()
}
