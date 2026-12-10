//! Alternar entre janelas abertas.

use std::path::Path;

use fuzzy_matcher::skim::SkimMatcherV2;

use crate::item::{fuzzy, Action, Item};
use crate::util::fold;
use crate::win;

fn item(w: &win::WinInfo, score: i64) -> Item {
    let app = w
        .exe
        .as_deref()
        .and_then(|e| Path::new(e).file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut it = Item::new("window", format!("win:{}", w.hwnd), &w.title, Action::Window(w.hwnd))
        .sub(format!("Janela aberta · {app}"))
        .glyph("▣")
        .score(score);
    if let Some(exe) = &w.exe {
        it = it.icon(format!("file:{exe}"));
    }
    it
}

/// Para a busca normal: casa pelo título ou pelo nome do programa.
pub fn search(qf: &str, m: &SkimMatcherV2) -> Vec<Item> {
    win::list_windows()
        .iter()
        .filter_map(|w| {
            let exe = w.exe.as_deref().and_then(|e| Path::new(e).file_stem()).map(|s| fold(&s.to_string_lossy()));
            let by_title = fuzzy(m, &fold(&w.title), qf);
            let by_exe = exe.and_then(|e| e.starts_with(qf).then_some(120));
            Some(item(w, by_title.max(by_exe)? - 40))
        })
        .collect()
}
