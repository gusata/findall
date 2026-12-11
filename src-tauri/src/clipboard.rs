//! Histórico da área de transferência (só texto, só em memória).

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

use crate::item::{Action, Item};
use crate::state::AppState;
use crate::util::{ago, now};

const MAX: usize = 50;
const MAX_LEN: usize = 100_000;

pub struct Clip {
    pub text: String,
    pub at: u64,
}

pub fn set(text: &str) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text.to_owned()))
        .map_err(|e| e.to_string())
}

/// Observa o clipboard: só lê o conteúdo quando o número de sequência muda (custo ~zero).
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let st = app.state::<AppState>();
            if !st.settings.read().unwrap().clipboard_history {
                continue;
            }
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq == last {
                continue;
            }
            if st.clip_pause.load(Ordering::SeqCst) || seq == st.clip_ignore.load(Ordering::SeqCst) {
                last = seq; // Ctrl+C da captura de seleção, ou a restauração depois dela
                continue;
            }
            last = seq;
            if crate::win::clipboard_is_private() {
                continue; // senha de gerenciador etc.: nunca entra no histórico
            }
            let Ok(text) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) else { continue };
            if text.trim().is_empty() || text.len() > MAX_LEN {
                continue;
            }
            let mut hist = st.clipboard.lock().unwrap();
            hist.retain(|c| c.text != text);
            hist.push_front(Clip { text, at: now() });
            hist.truncate(MAX);
        }
    });
}

pub fn search(hist: &VecDeque<Clip>, q: &str) -> Vec<Item> {
    let ql = q.trim().to_lowercase();
    let items: Vec<Item> = hist
        .iter()
        .enumerate()
        .filter(|(_, c)| ql.is_empty() || c.text.to_lowercase().contains(&ql))
        .take(20)
        .map(|(i, c)| {
            let one_line: String = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let preview: String = one_line.chars().take(140).collect();
            let lines = c.text.lines().count();
            let extra = if lines > 1 { format!(" · {lines} linhas") } else { String::new() };
            Item::new("clip", format!("clip:{i}"), preview, Action::Paste(c.text.clone()))
                .sub(format!("{}{extra}", ago(c.at)))
                .glyph("📋")
        })
        .collect();
    if items.is_empty() {
        let msg = if hist.is_empty() { "Histórico vazio: copie algo primeiro" } else { "Nada encontrado no histórico" };
        return vec![Item::new("clip", "clip:empty", msg, Action::Fill("cb ".into())).glyph("📋")];
    }
    items
}

/// Tira um texto do histórico.
pub fn forget(hist: &mut VecDeque<Clip>, text: &str) {
    hist.retain(|c| c.text != text);
}
