//! Frequência + recência de uso: o que você abre mais sobe no ranking.
//! Também guarda os itens fixados, que sempre ficam no topo quando aparecem.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::util::now;

const PIN_BOOST: i64 = 5000;

pub struct Usage {
    map: HashMap<String, (u32, u64)>,
    path: PathBuf,
    pinned: BTreeSet<String>,
    pins_path: PathBuf,
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write(path: &Path, json: String) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, json);
}

impl Usage {
    pub fn load(path: PathBuf) -> Self {
        let pins_path = path.with_file_name("pins.json");
        Self { map: read(&path), pinned: read(&pins_path), path, pins_path }
    }

    pub fn bump(&mut self, id: &str) {
        let e = self.map.entry(id.to_string()).or_insert((0, 0));
        e.0 += 1;
        e.1 = now();
        write(&self.path, serde_json::to_string(&self.map).unwrap());
    }

    pub fn boost(&self, id: &str) -> i64 {
        let pin = if self.pinned.contains(id) { PIN_BOOST } else { 0 };
        let Some(&(count, last)) = self.map.get(id) else { return pin };
        let days = now().saturating_sub(last) as f64 / 86400.0;
        pin + (count.min(30) as f64 * 15.0 / (1.0 + days / 7.0)) as i64
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.contains(id)
    }

    /// Fixa ou desafixa; devolve o estado novo.
    pub fn toggle_pin(&mut self, id: &str) -> bool {
        let now_pinned = if self.pinned.remove(id) {
            false
        } else {
            self.pinned.insert(id.to_string());
            true
        };
        write(&self.pins_path, serde_json::to_string(&self.pinned).unwrap());
        now_pinned
    }
}
