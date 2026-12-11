//! Snippets: textos prontos colados por palavra-chave.

use fuzzy_matcher::skim::SkimMatcherV2;

use crate::item::{fuzzy, Action, Item};
use crate::settings::Snippet;
use crate::util::fold;
use crate::win;

const WEEKDAYS: [&str; 7] = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];

/// Troca {date}, {time}, {datetime}, {weekday} e {clipboard}. {input:...} já vem preenchido
/// pelo launcher; {cursor} é tratado em `render`.
pub fn expand(text: &str) -> String {
    let (d, mo, y, h, mi, wd) = win::local_time();
    let date = format!("{d:02}/{mo:02}/{y}");
    let time = format!("{h:02}:{mi:02}");
    let mut out = text
        .replace("{datetime}", &format!("{date} {time}"))
        .replace("{date}", &date)
        .replace("{time}", &time)
        .replace("{weekday}", WEEKDAYS.get(wd as usize).copied().unwrap_or(""));
    if out.contains("{clipboard}") {
        let clip = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        out = out.replace("{clipboard}", &clip);
    }
    out
}

/// Texto final e quantas vezes apertar ← depois de colar para o cursor cair em {cursor}.
pub fn render(text: &str) -> (String, usize) {
    let out = expand(text);
    let Some(at) = out.find("{cursor}") else { return (out, 0) };
    let after = out[at + "{cursor}".len()..].replace("{cursor}", "");
    // \r\n conta como um caractere só para a seta.
    let back = after.replace("\r\n", "\n").chars().count();
    (format!("{}{after}", &out[..at]), back)
}

fn item(s: &Snippet, score: i64) -> Item {
    let one_line: String = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview: String = one_line.chars().take(80).collect();
    Item::new("snippet", format!("snip:{}", s.key), &s.name, Action::Snippet(s.text.clone()))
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

#[cfg(test)]
mod tests {
    #[test]
    fn cursor() {
        assert_eq!(super::render("Oi {cursor}, tudo bem?"), ("Oi , tudo bem?".into(), 11));
        assert_eq!(super::render("a{cursor}b\r\nc"), ("ab\r\nc".into(), 3));
        assert_eq!(super::render("sem cursor"), ("sem cursor".into(), 0));
    }
}
