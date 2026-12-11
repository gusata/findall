//! Popup do player de música: uma segunda janela, mais estreita, que desliza pra fora de baixo
//! do launcher quando tem algo tocando. Anima a própria janela (e não o conteúdo) pra manter
//! a borda e o acrylic nativos do Windows.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::state::AppState;
use crate::{media, win};

const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 64.0;
/// Distância entre o launcher e o player.
const GAP: f64 = 8.0;
const SLIDE: Duration = Duration::from_millis(240);

#[derive(Default)]
pub struct Player {
    /// Player à mostra (ou entrando).
    shown: AtomicBool,
    /// Falso durante a conversa com a IA.
    hidden_by_ui: AtomicBool,
    /// Muda a cada abertura do launcher: encerra o laço de atualização anterior.
    round: AtomicU64,
    /// Muda a cada animação: interrompe a que estiver rodando.
    anim: AtomicU64,
    tick: Mutex<()>,
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("player")
}

fn hwnd(w: &WebviewWindow) -> Option<*mut std::ffi::c_void> {
    w.hwnd().ok().map(|h| h.0)
}

pub fn setup(app: &AppHandle, effect: &str) -> tauri::Result<()> {
    app.manage(Player::default());
    let w = WebviewWindowBuilder::new(app, "player", WebviewUrl::App("player.html".into()))
        .title("FindAll — música")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false) // clicar nele não tira o foco do launcher (que fecharia)
        .visible(false)
        .additional_browser_args(crate::BROWSER_ARGS)
        .build()?;
    crate::apply_effect(&w, effect);
    if let Some(h) = hwnd(&w) {
        win::round_corners(h);
        win::prepare_popup(h);
        // Mesmo truque do launcher: sempre "mostrada", só que invisível.
        win::cloak(h, true);
        let _ = w.show();
    }
    Ok(())
}

/// Onde o player fica: centralizado embaixo do launcher. Devolve (x, y escondido atrás do
/// launcher, y final), em pixels físicos.
fn geometry(main: *mut std::ffi::c_void, scale: f64) -> Option<(i32, i32, i32)> {
    let (x, y, w, h) = win::window_rect(main)?;
    let (pw, ph) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
    let px = x + (w - pw) / 2;
    let hidden = (y + h - ph).max(y);
    let shown = y + h + (GAP * scale) as i32;
    Some((px, hidden, shown))
}

/// Desliza de `from` (0 = escondido atrás do launcher, 1 = no lugar) até `to`.
fn slide(app: AppHandle, to_shown: bool) {
    let st = app.state::<Player>();
    let id = st.anim.fetch_add(1, Ordering::SeqCst) + 1;
    let (Some(main), Some(p)) = (crate::main_window(&app), window(&app)) else { return };
    let (Some(mh), Some(ph)) = (hwnd(&main), hwnd(&p)) else { return };
    let scale = main.scale_factor().unwrap_or(1.0);
    let main_addr = mh as usize;
    let p_addr = ph as usize;
    std::thread::spawn(move || {
        let (mh, ph) = (main_addr as *mut std::ffi::c_void, p_addr as *mut std::ffi::c_void);
        let st = app.state::<Player>();
        let start = Instant::now();
        loop {
            if st.anim.load(Ordering::SeqCst) != id {
                return; // outra animação assumiu
            }
            let t = (start.elapsed().as_secs_f64() / SLIDE.as_secs_f64()).min(1.0);
            // Entrando: desacelera no fim. Saindo: acelera (some "pra dentro").
            let e = if to_shown { 1.0 - (1.0 - t).powi(3) } else { 1.0 - t * t * t };
            let Some((x, y0, y1)) = geometry(mh, scale) else { return };
            win::move_behind(ph, mh, x, y0 + ((y1 - y0) as f64 * e).round() as i32);
            if t >= 1.0 {
                break;
            }
            win::wait_frame();
        }
        if !to_shown {
            win::cloak(ph, true);
        }
    });
}

fn appear(app: &AppHandle) {
    let (Some(main), Some(p)) = (crate::main_window(app), window(app)) else { return };
    let (Some(mh), Some(ph)) = (hwnd(&main), hwnd(&p)) else { return };
    let scale = main.scale_factor().unwrap_or(1.0);
    let _ = p.set_size(PhysicalSize::new((WIDTH * scale) as u32, (HEIGHT * scale) as u32));
    if let Some((x, hidden, _)) = geometry(mh, scale) {
        win::move_behind(ph, mh, x, hidden);
    }
    win::cloak(ph, false);
    slide(app.clone(), true);
}

/// Some na hora (o launcher fechou).
pub fn hide_now(app: &AppHandle) {
    let st = app.state::<Player>();
    st.anim.fetch_add(1, Ordering::SeqCst);
    st.shown.store(false, Ordering::SeqCst);
    if let Some(h) = window(app).as_ref().and_then(hwnd) {
        win::cloak(h, true);
    }
}

/// Lê o que está tocando e mostra, atualiza ou recolhe o player.
pub fn tick(app: &AppHandle) {
    let st = app.state::<Player>();
    let _one = st.tick.lock().unwrap();
    let open = || app.state::<AppState>().open.load(Ordering::SeqCst);
    let m = if open() && !st.hidden_by_ui.load(Ordering::SeqCst) { media::state(app) } else { None };
    match m {
        Some(m) => {
            let _ = app.emit_to("player", "media", &m);
            if open() && !st.shown.swap(true, Ordering::SeqCst) {
                appear(app);
            }
        }
        None => {
            if st.shown.swap(false, Ordering::SeqCst) {
                slide(app.clone(), false); // recolhe pra dentro do launcher
            }
        }
    }
    // O launcher pode ter fechado enquanto a mídia era lida.
    if !open() {
        hide_now(app);
    }
}

/// O launcher abriu: atualiza o player a cada segundo enquanto ele estiver aberto.
pub fn start(app: &AppHandle) {
    let round = app.state::<Player>().round.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || loop {
        let st = app.state::<Player>();
        if st.round.load(Ordering::SeqCst) != round || !app.state::<AppState>().open.load(Ordering::SeqCst) {
            return;
        }
        tick(&app);
        std::thread::sleep(Duration::from_secs(1));
    });
}

/// Esconde (ou libera) o player por causa da interface, como na conversa com a IA.
pub fn set_hidden(app: &AppHandle, hidden: bool) {
    app.state::<Player>().hidden_by_ui.store(hidden, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || tick(&app));
}

/// O launcher mudou de altura: o player acompanha.
pub fn follow(app: &AppHandle) {
    let st = app.state::<Player>();
    if !st.shown.load(Ordering::SeqCst) {
        return;
    }
    // Se estiver animando, a própria animação já lê a posição nova a cada quadro.
    let (Some(main), Some(p)) = (crate::main_window(app), window(app)) else { return };
    let (Some(mh), Some(ph)) = (hwnd(&main), hwnd(&p)) else { return };
    let scale = main.scale_factor().unwrap_or(1.0);
    if let Some((x, _, y)) = geometry(mh, scale) {
        st.anim.fetch_add(1, Ordering::SeqCst);
        win::move_behind(ph, mh, x, y);
    }
}

/// Espaço (lógico) que o player ocupa embaixo do launcher, se estiver à mostra.
pub fn space_below(app: &AppHandle) -> f64 {
    let st = app.state::<Player>();
    if st.shown.load(Ordering::SeqCst) { GAP + HEIGHT } else { 0.0 }
}

/// A janela em primeiro plano é o player? (clique nele puxa o foco pro WebView2 dele)
pub fn owns(app: &AppHandle, foreground: isize) -> bool {
    let Some(ph) = window(app).as_ref().and_then(hwnd) else { return false };
    foreground != 0 && win::root(foreground) == ph as isize
}
