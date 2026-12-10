//! Snippets: textos prontos colados por palavra-chave.

use fuzzy_matcher::skim::SkimMatcherV2;

use crate::item::{fuzzy, Action, Item};
use crate::settings::Snippet;
use crate::util::fold;
use crate::win;

/// Troca {date}, {time} e {clipboard}.
pub fn expand(text: &str) -> String {
    let (d, mo, y, h, mi) = win::local_time();
    let mut out = text
        .replace("{date}", &format!("{d:02}/{mo:02}/{y}"))
        .replace("{time}", &format!("{h:02}:{mi:02}"));
    if out.contains("{clipboard}") {
        let clip = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        out = out.replace("{clipboard}", &clip);
    }
    out
}

fn item(s: &Snippet, score: i64) -> Item {
    let one_line: String = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview: String = one_line.chars().take(80).collect();
    Item::new("snippet", format!("snip:{}", s.key), &s.name, Action::Paste(expand(&s.text)))
        .sub(format!(";{} · {preview}", s.key))
        .glyph("✂")
        .score(score)
}

/// Busca normal: chave exata vale muito, nome por aproximação.
pub fn search(list: &[Snippet], qf: &str, m: &SkimMatcherV2) -> Vec<Item> {
    list.iter()
        .filter_map(|s| {
            let key = fold(&s.key);
            let by_key = if key == qf { Some(400) } else { key.starts_with(qf).then_some(180) };
            let score = by_key.max(fuzzy(m, &fold(&s.name), qf).map(|x| x - 30))?;
            Some(item(s, score))
        })
        .collect()
}

/// Modo ";": lista todos (ou filtra por chave/nome).
pub fn list(list: &[Snippet], qf: &str) -> Vec<Item> {
    let items: Vec<Item> = list
        .iter()
        .filter(|s| qf.is_empty() || fold(&s.key).contains(qf) || fold(&s.name).contains(qf))
        .map(|s| item(s, 0))
        .collect();
    if items.is_empty() {
        return vec![Item::new("snippet", "snip:none", "Nenhum snippet", Action::System("settings".into()))
            .sub("Crie os seus em Configurações → Snippets")
            .glyph("✂")];
    }
    items
}
