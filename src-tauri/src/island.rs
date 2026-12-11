//! Notificação em ilha no topo da tela (timer e lembrete que terminaram).
//!
//! Desce do topo, no centro do monitor do mouse, e para 12px abaixo da borda (240ms,
//! desacelerando). Depois de 6s sem interação (a página conta), encolhe pra uma pílula de 32px
//! que fica até você dispensar. Se chegar mais de uma, empilham pra baixo com 6px entre si.
//!
//! Como os chips, cada ilha é uma janela própria (acrylic e cantos nativos), criada no início,
//! "cloaked" e sem pegar o foco. O que se move é a janela; o conteúdo não anima.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::timers::{self, Timer};
use crate::win;

const SLOTS: usize = 4;
const W: f64 = 380.0;
const H: f64 = 56.0;
const PILL_H: f64 = 32.0;
const TOP: f64 = 12.0;
const GAP: f64 = 6.0;
const ENTER_MS: u64 = 240;
const MOVE_MS: u64 = 160;
const SNOOZE_MS: u64 = 5 * 60 * 1000;

#[derive(Serialize, Clone, Debug)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub reminder: bool,
    /// Pra "+5 min": recomeça com o mesmo nome e tipo.
    #[serde(skip)]
    label: String,
}

struct Shown {
    note: Note,
    slot: usize,
    compact: bool,
    /// Largura lógica da pílula (a página mede).
    pill_w: f64,
    /// Já apareceu (antes disso, espera a página desenhar).
    visible: bool,
}

#[derive(Default)]
struct Inner {
    /// De cima pra baixo.
    shown: Vec<Shown>,
    queue: VecDeque<Note>,
    /// Monitor da pilha atual: área útil e escala (escolhido quando a primeira aparece).
    monitor: Option<((i32, i32, i32, i32), f64)>,
}

pub struct Island {
    hwnds: Vec<isize>,
    /// Geração da animação de cada janela: uma nova cancela a anterior.
    anim: Vec<AtomicU64>,
    inner: Mutex<Inner>,
}

fn label(i: usize) -> String {
    format!("island{i}")
}

pub fn labels() -> Vec<String> {
    (0..SLOTS).map(label).collect()
}

pub fn setup(app: &AppHandle, effect: &str) -> tauri::Result<()> {
    let mut hwnds = Vec::new();
    for i in 0..SLOTS {
        let w = WebviewWindowBuilder::new(app, label(i), WebviewUrl::App(format!("island.html?i={i}").into()))
            .title("FindAll — aviso")
            .inner_size(W, H)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .shadow(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .visible(false)
            .additional_browser_args(crate::BROWSER_ARGS)
            .build()?;
        crate::apply_effect(&w, effect);
        let h = w.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        if h != 0 {
            let p = h as *mut std::ffi::c_void;
            win::round_corners(p);
            win::prepare_popup(p);
            win::cloak(p, true);
            let _ = w.show();
        }
        hwnds.push(h);
    }
    let anim = (0..SLOTS).map(|_| AtomicU64::new(0)).collect();
    app.manage(Island { hwnds, anim, inner: Mutex::new(Inner::default()) });
    Ok(())
}

fn hwnd(app: &AppHandle, slot: usize) -> Option<*mut std::ffi::c_void> {
    app.state::<Island>().hwnds.get(slot).copied().filter(|&h| h != 0).map(|h| h as *mut std::ffi::c_void)
}

/// Clicar numa ilha com o launcher aberto não conta como clique fora.
pub fn owns(app: &AppHandle, foreground: isize) -> bool {
    foreground != 0 && app.state::<Island>().hwnds.contains(&win::root(foreground))
}

fn note_for(t: &Timer) -> Note {
    let at = timers::clock_in(0);
    let (title, sub) = if t.reminder {
        let title = if t.label.is_empty() { "Lembrete".to_string() } else { t.label.clone() };
        (title, format!("Lembrete · {at}"))
    } else {
        let name = if t.label.is_empty() { "Timer".to_string() } else { capitalize(&t.label) };
        (format!("{name} terminou"), format!("Timer de {} · {at}", timers::fmt_duration(t.total / 1000)))
    };
    Note { id: t.id.clone(), title, sub, reminder: t.reminder, label: t.label.clone() }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Um timer ou lembrete terminou.
pub fn notify(app: &AppHandle, t: &Timer) {
    let note = note_for(t);
    win::notification_sound();
    let st = app.state::<Island>();
    let mut inner = st.inner.lock().unwrap();
    inner.queue.push_back(note);
    pump(app, &mut inner);
}

/// Põe na tela o que está na fila, se há janela livre.
fn pump(app: &AppHandle, inner: &mut Inner) {
    while let Some(slot) = (0..SLOTS).find(|s| !inner.shown.iter().any(|x| x.slot == *s)) {
        let Some(note) = inner.queue.pop_front() else { break };
        if inner.shown.is_empty() {
            inner.monitor = win::cursor_monitor();
        }
        let _ = app.emit_to(label(slot).as_str(), "island", serde_json::json!({ "note": &note, "compact": false }));
        inner.shown.push(Shown { note, slot, compact: false, pill_w: 160.0, visible: false });
    }
}

/// Retângulo (área visível, pixels físicos) de cada ilha, na ordem da pilha.
fn rects(inner: &Inner) -> Vec<(usize, (i32, i32, i32, i32))> {
    let Some(((l, t, r, _), scale)) = inner.monitor else { return Vec::new() };
    let px = |v: f64| (v * scale).round() as i32;
    let mut y = t + px(TOP);
    inner
        .shown
        .iter()
        .map(|s| {
            let (w, h) = if s.compact { (px(s.pill_w), px(PILL_H)) } else { (px(W), px(H)) };
            let rect = (l + (r - l - w) / 2, y, w, h);
            y += h + px(GAP);
            (s.slot, rect)
        })
        .collect()
}

/// Move (e redimensiona) a janela até o retângulo, animando no ritmo da tela. `from_y`: de
/// onde começa (a entrada vem de cima da borda); sem ele, sai de onde está.
fn animate(app: &AppHandle, slot: usize, to: (i32, i32, i32, i32), from_y: Option<i32>, ms: u64) {
    let Some(h) = hwnd(app, slot) else { return };
    let h = h as isize;
    let gen = app.state::<Island>().anim[slot].fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let p = h as *mut std::ffi::c_void;
        let place = |x: i32, y: i32, w: i32, hh: i32| {
            // Posição da área visível: a janela tem bordas invisíveis em volta.
            let (l, t, r, b) = win::client_frame(p).map(|(_, i)| i).unwrap_or_default();
            win::set_rect(p, x - l, y - t, w + l + r, hh + t + b);
        };
        let start_y = from_y.or_else(|| win::client_frame(p).map(|((_, y, _, _), _)| y)).unwrap_or(to.1);
        let t0 = Instant::now();
        loop {
            if app.state::<Island>().anim[slot].load(Ordering::SeqCst) != gen {
                return;
            }
            let k = (t0.elapsed().as_millis() as f64 / ms.max(1) as f64).min(1.0);
            let ease = 1.0 - (1.0 - k).powi(3);
            let y = start_y + ((to.1 - start_y) as f64 * ease).round() as i32;
            place(to.0, y, to.2, to.3);
            if k >= 1.0 {
                break;
            }
            win::wait_frame();
        }
        // De novo no fim: trocando de monitor (outra escala) as bordas mudam depois do 1º passo.
        std::thread::sleep(Duration::from_millis(30));
        place(to.0, to.1, to.2, to.3);
    });
}

/// Reposiciona a pilha (depois de dispensar, encolher ou crescer).
fn relayout(app: &AppHandle, inner: &Inner) {
    for (slot, rect) in rects(inner) {
        if inner.shown.iter().any(|s| s.slot == slot && s.visible) {
            animate(app, slot, rect, None, MOVE_MS);
        }
    }
}

fn with<R>(app: &AppHandle, f: impl FnOnce(&mut Inner) -> R) -> R {
    let st = app.state::<Island>();
    let mut inner = st.inner.lock().unwrap();
    f(&mut inner)
}

/// A página desenhou: aparece descendo do topo.
pub fn ready(app: &AppHandle, slot: usize, id: String) {
    with(app, |inner| {
        let Some(i) = inner.shown.iter().position(|s| s.slot == slot && s.note.id == id) else { return };
        if inner.shown[i].visible {
            return;
        }
        inner.shown[i].visible = true;
        let Some((_, rect)) = rects(inner).into_iter().find(|(s, _)| *s == slot) else { return };
        let ((_, top, _, _), _) = inner.monitor.unwrap_or_default();
        let Some(h) = hwnd(app, slot) else { return };
        // Começa logo acima da borda de cima e só então aparece.
        let from = top - rect.3 - 2;
        if let Some((_, (l, t, r, b))) = win::client_frame(h) {
            win::set_rect(h, rect.0 - l, from - t, rect.2 + l + r, rect.3 + t + b);
        }
        win::cloak(h, false);
        animate(app, slot, rect, Some(from), ENTER_MS);
    });
}

/// Encolhe pra pílula (6s sem interação) ou volta ao tamanho cheio (clicou na pílula).
pub fn set_compact(app: &AppHandle, slot: usize, compact: bool, width: f64) {
    with(app, |inner| {
        let Some(s) = inner.shown.iter_mut().find(|s| s.slot == slot) else { return };
        s.compact = compact;
        if compact {
            s.pill_w = width.clamp(80.0, W);
        }
        relayout(app, inner);
    });
}

/// OK (dispensa) ou "+5 min" (recomeça e dispensa).
pub fn action(app: &AppHandle, slot: usize, what: &str) {
    let snooze = with(app, |inner| {
        let i = inner.shown.iter().position(|s| s.slot == slot)?;
        let s = inner.shown.remove(i);
        app.state::<Island>().anim[slot].fetch_add(1, Ordering::SeqCst);
        if let Some(h) = hwnd(app, slot) {
            win::cloak(h, true);
        }
        let _ = app.emit_to(label(slot).as_str(), "island-clear", ());
        pump(app, inner);
        relayout(app, inner);
        // As que vieram da fila ainda não apareceram: aparecem quando a página avisar.
        (what == "snooze").then_some(s.note)
    });
    if let Some(n) = snooze {
        timers::start(app, SNOOZE_MS, &n.label, n.reminder);
    }
}
