//! Ícones reais (via shell do Windows) com cache em memória e em disco.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

use base64::Engine;
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::win;

const SIZE: i32 = 64;
/// Extensões cujo ícone é específico do arquivo; as demais compartilham o ícone por tipo.
const OWN_ICON: &[&str] = &["exe", "lnk", "url", "ico", "appref-ms", "msc"];

fn cache_key(key: &str) -> String {
    if let Some(path) = key.strip_prefix("file:") {
        let p = Path::new(path);
        match p.extension().and_then(|e| e.to_str()).map(str::to_lowercase) {
            Some(ext) if !OWN_ICON.contains(&ext.as_str()) => return format!("ext:{ext}"),
            None if p.is_dir() => return "dir".into(),
            _ => {}
        }
    }
    key.to_string()
}

fn parsing_name(key: &str) -> Option<String> {
    if let Some(id) = key.strip_prefix("shell:") {
        Some(format!(r"shell:AppsFolder\{id}"))
    } else {
        key.strip_prefix("file:").map(str::to_string)
    }
}

pub fn get(app: &AppHandle, key: &str) -> Option<String> {
    let st = app.state::<AppState>();
    let ck = cache_key(key);
    if let Some(v) = st.icons.lock().unwrap().get(&ck) {
        return v.clone();
    }
    let mut h = DefaultHasher::new();
    ck.hash(&mut h);
    let disk = st.cache_dir.join("icons").join(format!("{:016x}.png", h.finish()));
    let png = std::fs::read(&disk).ok().or_else(|| {
        let png = win::icon_png(&parsing_name(key)?, SIZE)?;
        let _ = std::fs::create_dir_all(disk.parent()?);
        let _ = std::fs::write(&disk, &png);
        Some(png)
    });
    let url = png.map(|p| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(p)));
    st.icons.lock().unwrap().insert(ck, url.clone());
    url
}

pub fn clear(app: &AppHandle) {
    let st = app.state::<AppState>();
    st.icons.lock().unwrap().clear();
    let _ = std::fs::remove_dir_all(st.cache_dir.join("icons"));
}
