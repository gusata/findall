//! Pega o texto selecionado na janela em foco: manda Ctrl+C, lê e devolve o clipboard
//! como estava. O histórico do clipboard ignora essa troca.

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

use crate::state::AppState;
use crate::win;

const MAX_LEN: usize = 100_000;

/// Janelas onde Ctrl+C sem seleção interromperia o processo em execução: terminais e
/// editores com terminal embutido. Nelas só se usa Ctrl+Insert.
const TERMINAL_CLASSES: &[&str] = &["CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass", "mintty", "VirtualConsoleClass", "PuTTY"];
const TERMINAL_APPS: &[&str] = &[
    "code.exe", "code - insiders.exe", "cursor.exe", "windsurf.exe", "wezterm-gui.exe", "alacritty.exe",
    "tabby.exe", "hyper.exe", "warp.exe", "idea64.exe", "pycharm64.exe", "webstorm64.exe", "rider64.exe",
    "clion64.exe", "goland64.exe", "zed.exe", "orca.exe",
];

fn is_terminal_like(hwnd: isize) -> bool {
    let class = win::window_class(hwnd);
    let exe = win::window_exe(hwnd)
        .and_then(|p| std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    TERMINAL_CLASSES.contains(&class.as_str()) || TERMINAL_APPS.contains(&exe.as_str())
}

fn wait_change(before: u32, ms: u64) -> bool {
    for _ in 0..ms / 20 {
        std::thread::sleep(Duration::from_millis(20));
        if unsafe { GetClipboardSequenceNumber() } != before {
            return true;
        }
    }
    false
}

pub fn capture(app: &AppHandle) -> Option<String> {
    win::wait_modifiers_released(1500);
    let st = app.state::<AppState>();
    st.clip_pause.store(true, Ordering::SeqCst);
    let result = grab();
    // A restauração muda o clipboard de novo: o histórico não deve registrar isso.
    st.clip_ignore.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
    st.clip_pause.store(false, Ordering::SeqCst);
    result
}

fn grab() -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let saved_text = cb.get_text().ok();
    let saved_image = if saved_text.is_none() { cb.get_image().ok().map(|i| i.to_owned_img()) } else { None };
    let before = unsafe { GetClipboardSequenceNumber() };

    // Ctrl+Insert primeiro (seguro em qualquer lugar); Ctrl+C só como reserva, fora de terminais.
    win::send_copy_insert();
    let mut changed = wait_change(before, 300);
    if !changed && !is_terminal_like(win::foreground_window()) {
        win::send_copy();
        changed = wait_change(before, 300);
    }
    if !changed {
        return None; // nada selecionado (ou o app não copia com Ctrl+C)
    }
    std::thread::sleep(Duration::from_millis(30)); // alguns apps põem vários formatos em sequência
    let text = cb.get_text().ok();

    let _ = match (saved_text, saved_image) {
        (Some(t), _) => cb.set_text(t),
        (None, Some(img)) => cb.set_image(img),
        (None, None) => cb.clear(),
    };
    text.filter(|t| !t.trim().is_empty() && t.len() <= MAX_LEN)
}

