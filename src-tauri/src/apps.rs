//! Índice de aplicativos: Menu Iniciar, Área de Trabalho e apps do shell (Store etc.).

use std::collections::HashSet;
use std::path::PathBuf;

use fuzzy_matcher::skim::SkimMatcherV2;
use serde::Deserialize;
use walkdir::WalkDir;

use crate::item::{fuzzy, Action, Item};
use crate::win::hidden;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Shell,
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub target: String,
    key: String,
}

impl Entry {
    fn new(name: String, kind: Kind, target: String) -> Self {
        let key = crate::util::fold(&name);
        Self { name, kind, target, key }
    }

    pub fn icon_key(&self) -> String {
        match self.kind {
            Kind::File => format!("file:{}", self.target),
            Kind::Shell => format!("shell:{}", self.target),
        }
    }

    fn to_item(&self, score: i64) -> Item {
        let action = match self.kind {
            Kind::File => Action::Open(self.target.clone()),
            Kind::Shell => Action::Shell(self.target.clone()),
        };
        Item::new("app", format!("app:{}", self.target), &self.name, action)
            .sub("Aplicativo")
            .icon(self.icon_key())
            .score(score)
    }
}

fn skip(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("uninstall") || n.contains("desinstal") || n.contains("readme")
}

fn roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Ok(base) = std::env::var(var) {
            roots.push(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(home).join("Desktop"));
    }
    roots
}

/// Varredura rápida (milissegundos) das pastas do Menu Iniciar.
pub fn scan_start_menu() -> Vec<Entry> {
    let mut out = Vec::new();
    for root in roots() {
        for e in WalkDir::new(root).max_depth(4).into_iter().filter_map(Result::ok) {
            let p = e.path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            if !matches!(ext.as_str(), "lnk" | "url" | "appref-ms") {
                continue;
            }
            let Some(name) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            if !skip(name) {
                out.push(Entry::new(name.to_string(), Kind::File, p.to_string_lossy().into_owned()));
            }
        }
    }
    out
}

#[derive(Deserialize)]
struct StartApp {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "AppID")]
    app_id: String,
}

/// Lista completa do shell (Store, Configurações, Calculadora...). ~1s, roda em background.
pub fn scan_shell_apps() -> Vec<Entry> {
    let out = hidden("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
        ])
        .output();
    let Ok(out) = out else { return Vec::new() };
    let text = String::from_utf8_lossy(&out.stdout);
    let value: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).unwrap_or_default();
    let items = match value {
        serde_json::Value::Array(a) => a,
        v @ serde_json::Value::Object(_) => vec![v],
        _ => Vec::new(),
    };
    items
        .into_iter()
        .filter_map(|v| serde_json::from_value::<StartApp>(v).ok())
        .filter(|a| !skip(&a.name))
        .map(|a| Entry::new(a.name, Kind::Shell, a.app_id))
        .collect()
}

/// Junta listas, priorizando a primeira quando o nome se repete.
pub fn merge(lists: impl IntoIterator<Item = Vec<Entry>>) -> Vec<Entry> {
    let mut seen = HashSet::new();
    lists
        .into_iter()
        .flatten()
        .filter(|e| seen.insert(e.key.clone()))
        .collect()
}

pub fn search(items: &[Entry], ql: &str, m: &SkimMatcherV2) -> Vec<Item> {
    items
        .iter()
        .filter_map(|e| Some(e.to_item(fuzzy(m, &e.key, ql)?)))
        .collect()
}
