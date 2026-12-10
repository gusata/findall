//! `kill <nome>`: encerra processos pelo nome do executável.

use std::collections::BTreeMap;

use crate::item::{Action, Item};
use crate::win;

const PROTECTED: &[&str] = &[
    "[system process]", "system", "registry", "memory compression", "secure system", "idle", "smss.exe",
    "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "fontdrvhost.exe",
    "dwm.exe", "spotlight.exe",
];

pub fn search(q: &str) -> Vec<Item> {
    let ql = q.trim().to_lowercase();
    let mut groups: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for name in win::processes() {
        let lower = name.to_lowercase();
        if !PROTECTED.contains(&lower.as_str()) {
            groups.entry(lower).or_insert((name, 0)).1 += 1;
        }
    }
    let mut found: Vec<_> = groups
        .into_iter()
        .filter(|(l, _)| ql.is_empty() || l.contains(&ql))
        .collect();
    found.sort_by_key(|(l, _)| !l.starts_with(&ql));
    found
        .into_iter()
        .take(10)
        .map(|(_, (name, n))| {
            let count = if n == 1 { "1 processo".to_string() } else { format!("{n} processos") };
            Item::new("kill", format!("kill:{name}"), format!("Encerrar {name}"), Action::Kill(name.clone()))
                .sub(count)
                .glyph("✕")
                .confirm()
        })
        .collect()
}
