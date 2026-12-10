//! Plugins por script: cada pasta em <config>/plugins tem um plugin.json.
//! O launcher roda o comando com a busca como último argumento e lê um JSON de itens do stdout.
//! Protocolo completo em plugins/README.md.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::item::{Action, Item};
use crate::win;

#[derive(Deserialize, Serialize, Clone)]
pub struct Plugin {
    pub name: String,
    pub keyword: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Deserialize)]
struct PluginItem {
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    glyph: Option<String>,
    action: Action,
}

pub fn load(root: &Path) -> Vec<Plugin> {
    let Ok(dirs) = std::fs::read_dir(root) else { return Vec::new() };
    dirs.filter_map(Result::ok)
        .filter_map(|d| {
            let text = std::fs::read_to_string(d.path().join("plugin.json")).ok()?;
            let mut p: Plugin = serde_json::from_str(&text).ok()?;
            p.dir = d.path();
            (!p.keyword.is_empty() && !p.keyword.contains(' ')).then_some(p)
        })
        .collect()
}

/// Na primeira execução, cria a pasta com um plugin de exemplo.
pub fn ensure_example(root: &Path) {
    if root.exists() {
        return;
    }
    let dir = root.join("uuid");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("plugin.json"), include_str!("../../plugins/uuid/plugin.json"));
        let _ = std::fs::write(dir.join("main.js"), include_str!("../../plugins/uuid/main.js"));
    }
}

pub fn run(p: &Plugin, q: &str) -> Vec<Item> {
    match execute(p, q) {
        Ok(items) => items,
        Err(e) => vec![Item::new("plugin", "plugin:error", format!("{}: erro", p.name), Action::Copy(e.clone()))
            .sub(e)
            .glyph("⚠")],
    }
}

fn execute(p: &Plugin, q: &str) -> Result<Vec<Item>, String> {
    let child = win::hidden(&p.command)
        .args(&p.args)
        .arg(q)
        .current_dir(&p.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("não consegui rodar '{}': {e}", p.command))?;
    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return Err(e.to_string()),
        Err(_) => {
            win::kill_tree(pid);
            return Err("demorou mais de 5s".into());
        }
    };
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().last().unwrap_or("saiu com erro").to_string());
    }
    let items: Vec<PluginItem> =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("saída não é um JSON válido: {e}"))?;
    Ok(items
        .into_iter()
        .enumerate()
        .map(|(i, it)| {
            Item::new("plugin", format!("plugin:{}:{i}", p.keyword), it.title, it.action)
                .sub(it.subtitle)
                .glyph(it.glyph.as_deref().unwrap_or("🧩"))
        })
        .collect())
}
