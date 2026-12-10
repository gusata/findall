//! Busca de arquivos: usa o Everything (es.exe) se existir, senão um índice próprio.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use walkdir::WalkDir;

use crate::item::{Action, Item};
use crate::util::{fold, pretty_path};
use crate::win::hidden;

pub struct FileEntry {
    name: String,
    lower: String,
    path: String,
    dir: bool,
}

const SKIP_DIRS: &[&str] = &[
    "node_modules", "target", "appdata", "$recycle.bin", "__pycache__", "venv", "dist", "build", "obj", "bin",
];
const MAX_ENTRIES: usize = 300_000;

pub fn build(folders: &[String]) -> Vec<FileEntry> {
    let mut out = Vec::new();
    for folder in folders {
        let walker = WalkDir::new(folder).max_depth(6).into_iter().filter_entry(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            e.depth() == 0 || !(n.starts_with('.') || n.starts_with('~') || (e.file_type().is_dir() && SKIP_DIRS.contains(&n.as_str())))
        });
        for e in walker.filter_map(Result::ok).filter(|e| e.depth() > 0) {
            let name = e.file_name().to_string_lossy().into_owned();
            out.push(FileEntry {
                lower: fold(&name),
                name,
                path: e.path().to_string_lossy().into_owned(),
                dir: e.file_type().is_dir(),
            });
            if out.len() >= MAX_ENTRIES {
                return out;
            }
        }
    }
    out
}

pub fn item(path: &str, dir: bool) -> Item {
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let parent = p.parent().map(|d| pretty_path(&d.to_string_lossy())).unwrap_or_default();
    Item::new(if dir { "folder" } else { "file" }, format!("file:{path}"), name, Action::Open(path.to_string()))
        .sub(parent)
        .icon(format!("file:{path}"))
}

pub fn search(index: &[FileEntry], q: &str, limit: usize) -> Vec<Item> {
    let ql = fold(q);
    let words: Vec<&str> = ql.split_whitespace().collect();
    let mut hits: Vec<(i64, &FileEntry)> = index
        .iter()
        .filter(|e| words.iter().all(|w| e.lower.contains(w)))
        .map(|e| {
            let mut s = -(e.name.len() as i64);
            if e.lower.starts_with(&ql) {
                s += 200;
            } else if e.lower.contains(&ql) {
                s += 100;
            }
            if e.dir {
                s += 20;
            }
            (s, e)
        })
        .collect();
    hits.sort_by_key(|x| std::cmp::Reverse(x.0));
    hits.into_iter().take(limit).map(|(_, e)| item(&e.path, e.dir)).collect()
}

pub fn everything_path() -> Option<&'static PathBuf> {
    static ES: OnceLock<Option<PathBuf>> = OnceLock::new();
    ES.get_or_init(|| {
        let mut candidates: Vec<PathBuf> = std::env::var("PATH")
            .unwrap_or_default()
            .split(';')
            .map(|d| Path::new(d).join("es.exe"))
            .collect();
        for base in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(b) = std::env::var(base) {
                candidates.push(Path::new(&b).join(r"Everything\es.exe"));
            }
        }
        candidates.into_iter().find(|p| p.is_file())
    })
    .as_ref()
}

/// Busca no disco inteiro pelo Everything. `None` se não estiver instalado/rodando.
pub fn everything(q: &str, limit: usize) -> Option<Vec<Item>> {
    let es = everything_path()?;
    let out = hidden(&es.to_string_lossy())
        .args(["-n", &limit.to_string()])
        .args(q.split_whitespace())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| item(l.trim(), Path::new(l.trim()).is_dir()))
            .collect(),
    )
}

// ---------- índice ao vivo ----------

use std::collections::HashSet;
use std::time::Duration;

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecursiveMode, Watcher};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const TEMP_EXT: &[&str] = &["tmp", "crdownload", "part", "partial", "download"];

/// Só olha o trecho do caminho abaixo da pasta observada (`roots`): uma pasta configurada
/// dentro de, por exemplo, D:\build\ não pode ser ignorada por inteiro.
fn excluded(path: &Path, roots: &[PathBuf]) -> bool {
    let rel = roots.iter().find_map(|r| path.strip_prefix(r).ok()).unwrap_or(path);
    let temp = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TEMP_EXT.contains(&e.to_lowercase().as_str()));
    temp || rel.components().any(|c| {
        let n = c.as_os_str().to_string_lossy().to_lowercase();
        n.starts_with('.') || n.starts_with('~') || SKIP_DIRS.contains(&n.as_str())
    })
}

/// Mudanças acumuladas de um lote de eventos.
#[derive(Default)]
struct Batch {
    roots: Vec<PathBuf>,
    removed: HashSet<PathBuf>,
    added: Vec<PathBuf>,
}

impl Batch {
    fn take(&mut self, event: notify::Event) {
        let paths = event.paths;
        match event.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To)) => self.added.extend(paths),
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => self.removed.extend(paths),
            EventKind::Modify(ModifyKind::Name(_)) => {
                // Both (de → para) ou indefinido: remove tudo e re-adiciona o que existir.
                self.removed.extend(paths.iter().cloned());
                self.added.extend(paths);
            }
            _ => {}
        }
    }

    /// Aplica o lote numa passada: O(índice) por lote, não por evento.
    fn apply(self, index: &mut Vec<FileEntry>) {
        if !self.removed.is_empty() {
            index.retain(|e| !Path::new(&e.path).ancestors().any(|a| self.removed.contains(a)));
        }
        if self.added.is_empty() {
            return;
        }
        let mut known: HashSet<String> = index.iter().map(|e| e.path.clone()).collect();
        for path in self.added {
            if excluded(&path, &self.roots) || !path.exists() {
                continue; // arquivo temporário que já sumiu, por exemplo
            }
            let p = path.to_string_lossy().into_owned();
            if !known.insert(p.clone()) {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            let dir = path.is_dir();
            index.push(FileEntry { lower: fold(&name), name, path: p, dir });
            if dir {
                // Pasta movida pra dentro: indexa o conteúdo também.
                let inner = build(&[path.to_string_lossy().into_owned()]);
                index.extend(inner.into_iter().filter(|e| known.insert(e.path.clone())));
            }
        }
    }
}

/// Observa as pastas e atualiza o índice quase na hora. Soltar o watcher encerra a thread.
pub fn watch(app: AppHandle, folders: &[String]) -> Option<notify::RecommendedWatcher> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx).ok()?;
    for f in folders {
        let _ = watcher.watch(Path::new(f), RecursiveMode::Recursive);
    }
    let roots: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
    std::thread::spawn(move || {
        // Espera um evento, junta os que chegarem nos próximos 300ms e aplica de uma vez.
        while let Ok(first) = rx.recv() {
            let mut batch = Batch { roots: roots.clone(), ..Default::default() };
            if let Ok(e) = first {
                batch.take(e);
            }
            while let Ok(next) = rx.recv_timeout(Duration::from_millis(300)) {
                if let Ok(e) = next {
                    batch.take(e);
                }
            }
            let st = app.state::<AppState>();
            batch.apply(&mut st.files.write().unwrap());
        }
    });
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusions() {
        let roots = [PathBuf::from(r"C:\u\Documents"), PathBuf::from(r"D:\build\proj")];
        let ex = |p: &str| excluded(Path::new(p), &roots);
        assert!(ex(r"C:\u\Downloads\x.crdownload"));
        assert!(ex(r"C:\u\Documents\proj\node_modules\a.js"));
        assert!(ex(r"C:\u\Documents\.git\HEAD"));
        assert!(!ex(r"C:\u\Documents\Relatório.pdf"));
        // "build" acima da pasta observada não conta; abaixo, conta.
        assert!(!ex(r"D:\build\proj\notas.txt"));
        assert!(ex(r"D:\build\proj\build\out.txt"));
    }

    #[test]
    fn batch_add_remove() {
        let dir = std::env::temp_dir().join("spotlight-watch-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("a.txt"), "x").unwrap();
        std::fs::write(dir.join("b.txt"), "x").unwrap();

        // Pasta nova "sub" (com a.txt dentro) + b.txt, repetidos: sem duplicar.
        let mut index = Vec::new();
        let mut batch = Batch { roots: vec![dir.clone()], ..Default::default() };
        batch.added = vec![dir.join("sub"), dir.join("b.txt"), dir.join("b.txt"), dir.join("sub").join("a.txt")];
        batch.apply(&mut index);
        assert_eq!(index.len(), 3);

        // Remover a pasta remove o que está dentro dela.
        let mut batch = Batch { roots: vec![dir.clone()], ..Default::default() };
        batch.removed.insert(dir.join("sub"));
        batch.apply(&mut index);
        let names: Vec<&str> = index.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["b.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
