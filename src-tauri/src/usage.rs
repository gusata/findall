//! Frequência + recência de uso: o que você abre mais sobe no ranking.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::util::now;

pub struct Usage {
    map: HashMap<String, (u32, u64)>,
    path: PathBuf,
}

impl Usage {
    pub fn load(path: PathBuf) -> Self {
        let map = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { map, path }
    }

    pub fn bump(&mut self, id: &str) {
        let e = self.map.entry(id.to_string()).or_insert((0, 0));
        e.0 += 1;
        e.1 = now();
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, serde_json::to_string(&self.map).unwrap());
    }

    pub fn boost(&self, id: &str) -> i64 {
        let Some(&(count, last)) = self.map.get(id) else { return 0 };
        let days = now().saturating_sub(last) as f64 / 86400.0;
        (count.min(30) as f64 * 15.0 / (1.0 + days / 7.0)) as i64
    }
}
