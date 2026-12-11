//! Junta todos os provedores numa lista só, na ordem certa.

use std::collections::HashSet;

use tauri::{AppHandle, Manager};

use crate::item::{fuzzy, matcher, Action, Item};
use crate::settings::WebShortcut;
use crate::state::AppState;
use crate::util::{fold, url_encode};
use crate::{agents, ai, timers, apps, calc, clipboard, convert, files, layout, plugins, procs, recent, snippets, system, winlist};

/// "kill chrome" com word("kill") → Some("chrome"); "kill" → Some("").
fn word<'a>(q: &'a str, kw: &str) -> Option<&'a str> {
    if q.eq_ignore_ascii_case(kw) {
        return Some("");
    }
    let head = q.get(..kw.len())?;
    let rest = q.get(kw.len()..)?;
    (head.eq_ignore_ascii_case(kw) && rest.starts_with(' ')).then(|| rest.trim())
}

fn web_item(w: &WebShortcut, q: &str) -> Item {
    let url = w.url.replace("{q}", &url_encode(q));
    Item::new("web", format!("web:{}", w.key), format!("Buscar \"{q}\" no {}", w.name), Action::Open(url))
        .sub(format!("{} · {}", w.name, w.key))
        .glyph("↗")
}

pub fn search(app: &AppHandle, raw: &str) -> Vec<Item> {
    let st = app.state::<AppState>();
    let settings = st.settings.read().unwrap().clone();
    let q = raw.trim_start();

    // ---- modos com prefixo ----
    if let Some(prompt) = q.strip_prefix('?') {
        return ai::items(&st.ai, &settings, prompt.trim());
    }
    if let Some(cmd) = q.strip_prefix('>') {
        let cmd = cmd.trim();
        let title = if cmd.is_empty() { "Digite um comando…" } else { cmd };
        return vec![Item::new("term", "term", title, Action::Run(cmd.into()))
            .sub("Executar no PowerShell")
            .glyph(">_")];
    }
    if let Some(rest) = q.strip_prefix(';') {
        return snippets::list(&settings.snippets, &fold(rest.trim()));
    }
    if let Some(rest) = word(q, "cb") {
        return clipboard::search(&st.clipboard.lock().unwrap(), rest);
    }
    if let Some(rest) = word(q, "kill") {
        return procs::search(rest);
    }
    if let Some(rest) = word(q, "agentes") {
        return agents::list(app, &fold(rest));
    }
    if let Some(rest) = word(q, "timer") {
        return timers::timer_items(app, rest);
    }
    if let Some(rest) = word(q, "lembrar").or_else(|| word(q, "lembrete")) {
        return timers::remind_items(rest);
    }
    if let Some(rest) = word(q, "janela") {
        return layout::list(app, &fold(rest));
    }
    let plugin = {
        let list = st.plugins.read().unwrap();
        list.iter().find_map(|p| word(q, &p.keyword).map(|rest| (p.clone(), rest.to_string())))
    };
    if let Some((p, rest)) = plugin {
        return plugins::run(&p, &rest);
    }

    // ---- busca normal ----
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let qf = fold(q);
    let m = matcher();
    let mut out = Vec::new();

    // "yt lofi" → busca no YouTube primeiro (mas o resto continua aparecendo).
    if let Some((w, rest)) = settings
        .web
        .iter()
        .find_map(|w| word(q, &w.key).filter(|r| !r.is_empty()).map(|r| (w, r)))
    {
        out.push(web_item(w, rest));
    }
    if let Some(v) = calc::eval(q) {
        out.push(Item::new("calc", "calc", &v, Action::Copy(v.clone())).sub(format!("{q} =")).glyph("="));
    }
    if let Some(it) = convert::convert(q, st.rates.read().unwrap().as_ref(), &settings.currency) {
        out.push(it);
    }

    let mut ranked = apps::search(&st.apps.read().unwrap(), &qf, &m);
    ranked.extend(system::search(&qf, &m));
    ranked.extend(snippets::search(&settings.snippets, &qf, &m));
    ranked.extend(winlist::search(&qf, &m));
    ranked.extend(layout::search(app, &qf, &m));
    ranked.extend(agents::search(app, &qf, &m));
    for w in &settings.web {
        if let Some(s) = fuzzy(&m, &fold(&w.name), &qf) {
            ranked.push(
                Item::new("web", format!("webkw:{}", w.key), &w.name, Action::Fill(format!("{} ", w.key)))
                    .sub(format!("Buscar no {} · digite \"{} \"", w.name, w.key))
                    .glyph("↗")
                    .score(s - 60),
            );
        }
    }
    for p in st.plugins.read().unwrap().iter() {
        let by_kw = fold(&p.keyword).starts_with(&qf).then_some(150);
        if let Some(s) = fuzzy(&m, &fold(&p.name), &qf).max(by_kw) {
            ranked.push(
                Item::new("plugin", format!("pluginkw:{}", p.keyword), &p.name, Action::Fill(format!("{} ", p.keyword)))
                    .sub(format!("Plugin · digite \"{} \"", p.keyword))
                    .glyph("🧩")
                    .score(s - 40),
            );
        }
    }
    {
        let usage = st.usage.lock().unwrap();
        for it in &mut ranked {
            it.score += usage.boost(&it.id);
            it.pinned = usage.is_pinned(&it.id);
        }
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    // Várias janelas do mesmo app não podem empurrar os apps pra fora da lista.
    let mut windows = 0;
    ranked.retain(|it| {
        windows += (it.kind == "window") as usize;
        it.kind != "window" || windows <= 3
    });
    ranked.truncate(7);
    out.extend(ranked);

    // Arquivos: recentes primeiro (não dependem de índice), depois Everything ou índice próprio.
    if q.chars().count() >= 2 {
        let mut seen = HashSet::new();
        let recents = recent::search(&st.recent.read().unwrap(), &qf, 3);
        let indexed = files::everything(q, 6).unwrap_or_else(|| files::search(&st.files.read().unwrap(), q, 6));
        let found: Vec<Item> = recents
            .into_iter()
            .chain(indexed)
            .filter(|it| seen.insert(it.id.to_lowercase()))
            .take(6)
            .collect();
        out.extend(found);
    }

    if settings.web_fallback {
        if let Some(w) = settings.web.first() {
            out.push(web_item(w, q));
        }
    }
    if let Some(cli) = st.ai.pick(&settings.ai) {
        out.push(
            Item::new("ai", "ai", format!("Perguntar ao {}: {q}", cli.label), Action::Ai(q.into()))
                .sub("Ou comece a busca com ?")
                .glyph("✦"),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::word;

    #[test]
    fn prefix_words() {
        assert_eq!(word("kill chrome", "kill"), Some("chrome"));
        assert_eq!(word("kill", "kill"), Some(""));
        assert_eq!(word("killer", "kill"), None);
        assert_eq!(word("yt lofi beats", "yt"), Some("lofi beats"));
        assert_eq!(word("g", "gh"), None);
        assert_eq!(word("çã x", "g"), None);
    }
}
