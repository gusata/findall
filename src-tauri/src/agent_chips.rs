//! Faixa de agentes: chips de vidro (32×32) centralizados acima do launcher, um por agente
//! trabalhando, esperando ou que terminou há pouco, e um balão de detalhes sobre o chip aberto.
//!
//! Cada chip é uma janela própria (o acrylic e os cantos nativos do Windows são por janela),
//! e o balão também. Todas são criadas no início, ficam "cloaked" (invisíveis, mas desenhando)
//! e não pegam o foco. Quem decide o que está aberto/selecionado é o launcher (main.js); aqui
//! só posiciona, mostra e repassa os cliques.

use std::sync::atomic::Ordering;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::agents::Row;
use crate::state::AppState;
use crate::timers::{self, Timer};
use crate::win;

pub const MAX: usize = 8;
const CHIP: f64 = 32.0;
const GAP: f64 = 6.0;
/// Distância entre a base dos chips e o topo do launcher (e entre o balão e os chips).
const ABOVE: f64 = 8.0;
const BALLOON_W: f64 = 340.0;

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Slot {
    /// "agent", "timer" ou "more" (o "+N" dos agentes que não couberam).
    pub kind: &'static str,
    pub id: String,
    pub row: Option<Row>,
    pub timer: Option<Timer>,
    /// Quantos agentes o "+N" representa.
    pub n: usize,
}

#[derive(Serialize, Clone)]
struct ChipPayload<'a> {
    slot: Option<&'a Slot>,
    open: bool,
    focused: bool,
    /// Animação de entrada (o launcher acabou de abrir).
    enter: bool,
}

#[derive(Serialize, Clone)]
struct BalloonPayload<'a> {
    id: &'a str,
    row: Option<&'a Row>,
    timer: Option<&'a Timer>,
    action: usize,
    focused: bool,
    enter: bool,
}

#[derive(Default)]
struct Inner {
    slots: Vec<Slot>,
    /// Últimos agentes recebidos (pra remontar a faixa quando só os timers mudam).
    rows: Vec<Row>,
    /// Agente com o balão aberto.
    open: Option<String>,
    /// Chip com o foco do teclado.
    focused: Option<usize>,
    /// Ação selecionada no balão.
    action: usize,
    /// Escondidos pela interface (conversa com a IA).
    hidden_by_ui: bool,
    /// Chips revelados (sem cloak).
    shown: [bool; MAX],
    /// Chip que já recebeu conteúdo e pode ser revelado quando a página avisar.
    wanted: [bool; MAX],
    balloon_height: f64,
    balloon_shown: bool,
    /// Agente cujo balão está esperando a página medir o conteúdo pra aparecer.
    balloon_pending: Option<String>,
    enter: bool,
}

/// As janelas são guardadas pelo HWND: as funções do Tauri que leem a janela (hwnd(),
/// scale_factor()...) passam pela thread principal e travariam se chamadas com o lock pego.
pub struct Chips {
    /// Chips 0..MAX e, por último, o balão.
    hwnds: Vec<isize>,
    main: isize,
    inner: Mutex<Inner>,
}

const BALLOON: usize = MAX;

fn handle(app: &AppHandle, i: usize) -> Option<*mut std::ffi::c_void> {
    app.state::<Chips>().hwnds.get(i).copied().filter(|&h| h != 0).map(|h| h as *mut std::ffi::c_void)
}

fn chip_label(i: usize) -> String {
    format!("chip{i}")
}

fn hwnd(w: &WebviewWindow) -> Option<*mut std::ffi::c_void> {
    w.hwnd().ok().map(|h| h.0)
}

fn build(app: &AppHandle, label: &str, url: &str, w: f64, h: f64, effect: &str) -> tauri::Result<isize> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title("FindAll — agentes")
        .inner_size(w, h)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false) // clicar não tira o foco do input do launcher
        .visible(false)
        .additional_browser_args(crate::BROWSER_ARGS)
        .build()?;
    crate::apply_effect(&win, effect);
    let Some(h) = hwnd(&win) else { return Ok(0) };
    win::round_corners(h);
    win::prepare_popup(h);
    win::cloak(h, true); // sempre "mostrada", só que invisível: aparece sem piscar
    let _ = win.show();
    Ok(h as isize)
}

pub fn setup(app: &AppHandle, effect: &str) -> tauri::Result<()> {
    let mut hwnds = Vec::new();
    for i in 0..MAX {
        hwnds.push(build(app, &chip_label(i), &format!("chip.html?i={i}"), CHIP, CHIP, effect)?);
    }
    hwnds.push(build(app, "balloon", "balloon.html", BALLOON_W, 200.0, effect)?);
    let main = crate::main_window(app).and_then(|w| hwnd(&w)).map(|h| h as isize).unwrap_or(0);
    app.manage(Chips { hwnds, main, inner: Mutex::new(Inner { balloon_height: 200.0, ..Default::default() }) });
    Ok(())
}

/// Labels de todas as janelas da faixa (pra aplicar o efeito de fundo, por exemplo).
pub fn labels() -> Vec<String> {
    (0..MAX).map(chip_label).chain(["balloon".to_string()]).collect()
}

/// Agentes primeiro, timers no fim (até 3). Se os agentes não couberem no que sobra, o
/// último lugar deles vira "+N".
fn slots_for(rows: &[Row], timers: &[Timer]) -> Vec<Slot> {
    let timers = &timers[..timers.len().min(3)];
    let room = MAX - timers.len();
    let agent = |r: &Row| Slot { kind: "agent", id: r.agent.id.clone(), row: Some(r.clone()), timer: None, n: 0 };
    let mut out: Vec<Slot> = if rows.len() <= room {
        rows.iter().map(agent).collect()
    } else {
        let mut v: Vec<Slot> = rows[..room - 1].iter().map(agent).collect();
        let n = rows.len() - (room - 1);
        v.push(Slot { kind: "more", id: "more".into(), row: None, timer: None, n });
        v
    };
    out.extend(timers.iter().map(|t| Slot { kind: "timer", id: t.id.clone(), row: None, timer: Some(t.clone()), n: 0 }));
    out
}

/// Largura lógica do chip: o de timer cabe o relógio ("24:12", ou "1:02:03").
fn slot_w(s: &Slot) -> f64 {
    match &s.timer {
        Some(t) if t.left(timers::now_ms()) >= 3_600_000 => 100.0,
        Some(_) => 84.0,
        None => CHIP,
    }
}

fn on(app: &AppHandle) -> bool {
    app.state::<AppState>().settings.read().unwrap().agents_bar
}

fn rebuild(app: &AppHandle, inner: &mut Inner) {
    let rows = if on(app) { inner.rows.clone() } else { Vec::new() };
    inner.slots = slots_for(&rows, &timers::chips(app));
}

fn active(app: &AppHandle, inner: &Inner) -> bool {
    app.state::<AppState>().open.load(Ordering::SeqCst) && !inner.hidden_by_ui && !inner.slots.is_empty()
}

struct Geometry {
    scale: f64,
    /// Esquerda e largura do launcher, topo dos chips, em pixels físicos.
    lx: i32,
    lw: i32,
    chip_y: i32,
    /// Esquerda e largura de cada chip.
    xs: Vec<(i32, i32)>,
    work_top: i32,
    work_right: i32,
    /// Bordas invisíveis (iguais em todas as nossas janelas sem decoração, na mesma escala):
    /// as posições aqui são da área visível, e a janela é maior que ela.
    insets: (i32, i32, i32, i32),
}

impl Geometry {
    fn place(&self, h: *mut std::ffi::c_void, x: i32, y: i32, w: i32, h_: i32) {
        let (l, t, r, b) = self.insets;
        win::set_rect(h, x - l, y - t, w + l + r, h_ + t + b);
    }
}

fn geometry(app: &AppHandle, slots: &[Slot]) -> Option<Geometry> {
    let mh = app.state::<Chips>().main as *mut std::ffi::c_void;
    let ((lx, ly, lw, _), insets) = win::client_frame(mh)?;
    // O launcher tem largura lógica fixa: a escala sai dela (sem perguntar ao Tauri).
    let scale = lw as f64 / crate::WIDTH;
    let px = |v: f64| (v * scale).round() as i32;
    let widths: Vec<i32> = slots.iter().map(|s| px(slot_w(s))).collect();
    let row_w = widths.iter().sum::<i32>() + (widths.len() as i32 - 1).max(0) * px(GAP);
    let mut x = lx + (lw - row_w) / 2;
    let xs = widths
        .iter()
        .map(|&w| {
            let at = (x, w);
            x += w + px(GAP);
            at
        })
        .collect();
    Some(Geometry {
        scale,
        lx,
        lw,
        chip_y: ly - px(ABOVE) - px(CHIP),
        xs,
        work_top: win::work_top(mh).unwrap_or(i32::MIN),
        work_right: win::work_right(mh).unwrap_or(i32::MAX),
        insets,
    })
}

fn cloak_slot(app: &AppHandle, i: usize, on: bool) {
    if let Some(h) = handle(app, i) {
        win::cloak(h, on);
    }
}

/// Posiciona o balão sobre o chip aberto (base 8px acima dos chips, sem passar das bordas
/// do launcher). Devolve falso se não há balão pra mostrar.
fn place_balloon(app: &AppHandle, inner: &Inner, g: &Geometry) -> bool {
    let Some(idx) = inner.open.as_ref().and_then(|id| inner.slots.iter().position(|s| &s.id == id)) else {
        return false;
    };
    let Some(h) = handle(app, BALLOON) else { return false };
    let px = |v: f64| (v * g.scale).round() as i32;
    let (bw, bh) = (px(BALLOON_W), px(inner.balloon_height));
    let Some(&(cx, cw)) = g.xs.get(idx) else { return false };
    let center = cx + cw / 2 - g.lx;
    let left = (center - bw / 2).clamp(0, (g.lw - bw).max(0));
    let y = g.chip_y - px(ABOVE) - bh;
    if y >= g.work_top {
        g.place(h, g.lx + left, y, bw, bh);
    } else {
        // Não cabe acima (launcher alto na tela): abre ao lado, alinhado ao topo dos chips,
        // à direita do launcher (ou à esquerda, se faltar espaço). A busca não se mexe.
        let right = g.lx + g.lw + px(ABOVE);
        let x = if right + bw <= g.work_right { right } else { g.lx - px(ABOVE) - bw };
        g.place(h, x, g.chip_y.max(g.work_top), bw, bh);
    }
    true
}

/// Recalcula tudo: posições, conteúdo de cada chip, balão e o que o launcher precisa saber.
fn layout(app: &AppHandle, inner: &mut Inner) {
    let enter = std::mem::take(&mut inner.enter);
    if !active(app, inner) {
        hide_windows(app, inner);
        return;
    }
    let n = inner.slots.len();
    let Some(g) = geometry(app, &inner.slots) else { return };
    let px = |v: f64| (v * g.scale).round() as i32;
    for i in 0..MAX {
        let label = chip_label(i);
        let Some(h) = handle(app, i) else { continue };
        if i < n {
            let slot = &inner.slots[i];
            let (x, w) = g.xs[i];
            g.place(h, x, g.chip_y, w, px(CHIP));
            let payload = ChipPayload {
                slot: Some(slot),
                open: inner.open.as_deref() == Some(slot.id.as_str()),
                focused: inner.focused == Some(i),
                enter,
            };
            let _ = app.emit_to(label.as_str(), "chip", payload);
            // Já visível: o conteúdo troca no lugar. Novo: só aparece quando a página desenhar.
            inner.wanted[i] = true;
        } else {
            inner.wanted[i] = false;
            if inner.shown[i] {
                inner.shown[i] = false;
                win::cloak(h, true);
            }
        }
    }

    // Balão
    let open_slot = inner
        .open
        .as_ref()
        .and_then(|id| inner.slots.iter().find(|s| &s.id == id))
        .filter(|s| s.kind != "more")
        .cloned();
    match open_slot {
        Some(s) => {
            let payload = BalloonPayload {
                id: &s.id,
                row: s.row.as_ref(),
                timer: s.timer.as_ref(),
                action: inner.action,
                focused: inner.focused.is_some(),
                enter,
            };
            let _ = app.emit_to("balloon", "balloon", payload);
            if inner.balloon_shown {
                place_balloon(app, inner, &g);
            } else {
                inner.balloon_pending = Some(s.id.clone()); // aparece quando a página medir
            }
        }
        None => {
            inner.balloon_pending = None;
            if std::mem::take(&mut inner.balloon_shown) {
                cloak_slot(app, BALLOON, true);
            }
        }
    }
    let _ = app.emit_to("main", "chips", &inner.slots);
}

fn hide_windows(app: &AppHandle, inner: &mut Inner) {
    for i in 0..MAX {
        inner.wanted[i] = false;
        if std::mem::take(&mut inner.shown[i]) {
            cloak_slot(app, i, true);
        }
    }
    inner.balloon_pending = None;
    if std::mem::take(&mut inner.balloon_shown) {
        cloak_slot(app, BALLOON, true);
    }
}

fn with<R>(app: &AppHandle, f: impl FnOnce(&mut Inner) -> R) -> R {
    let chips = app.state::<Chips>();
    let mut inner = chips.inner.lock().unwrap();
    f(&mut inner)
}

/// Lista nova de agentes (o observador chama a cada mudança).
pub fn update(app: &AppHandle, rows: &[Row]) {
    with(app, |inner| {
        inner.rows = rows.to_vec();
        rebuild(app, inner);
        settle(inner);
        layout(app, inner);
    });
}

/// Os timers mudaram (criou, pausou, terminou...).
pub fn refresh(app: &AppHandle) {
    if app.try_state::<Chips>().is_none() {
        return;
    }
    with(app, |inner| {
        rebuild(app, inner);
        settle(inner);
        layout(app, inner);
    });
}

/// Depois de a lista mudar: o balão aberto que sumiu fecha, o foco fica dentro da faixa.
fn settle(inner: &mut Inner) {
    if inner.open.as_ref().is_some_and(|id| !inner.slots.iter().any(|s| &s.id == id)) {
        inner.open = None;
    }
    if inner.focused.is_some_and(|i| i >= inner.slots.len()) {
        inner.focused = if inner.slots.is_empty() { None } else { Some(inner.slots.len() - 1) };
    }
}

/// O launcher abriu.
pub fn show(app: &AppHandle) {
    let rows = crate::agents::rows(app);
    with(app, |inner| {
        inner.rows = rows;
        rebuild(app, inner);
        inner.open = None;
        inner.focused = None;
        inner.action = 0;
        inner.enter = true;
        layout(app, inner);
    });
}

/// O launcher fechou: tudo some na hora.
pub fn hide(app: &AppHandle) {
    with(app, |inner| {
        inner.open = None;
        inner.focused = None;
        hide_windows(app, inner);
    });
}

/// Conversa com a IA: some, igual ao player.
pub fn set_hidden(app: &AppHandle, hidden: bool) {
    with(app, |inner| {
        if inner.hidden_by_ui == hidden {
            return;
        }
        inner.hidden_by_ui = hidden;
        if hidden {
            inner.open = None;
            inner.focused = None;
        }
        layout(app, inner);
    });
}

/// Estado vindo do launcher: qual balão está aberto, qual chip tem o foco, qual ação.
pub fn set_state(app: &AppHandle, open: Option<String>, focused: Option<usize>, action: usize) {
    with(app, |inner| {
        inner.open = open.filter(|id| inner.slots.iter().any(|s| &s.id == id && s.kind != "more"));
        inner.focused = focused.filter(|&i| i < inner.slots.len());
        inner.action = action;
        layout(app, inner);
    });
}

/// A página do chip desenhou o conteúdo: pode revelar.
pub fn chip_ready(app: &AppHandle, slot: usize) {
    with(app, |inner| {
        if slot < MAX && inner.wanted[slot] && !inner.shown[slot] && active(app, inner) {
            inner.shown[slot] = true;
            cloak_slot(app, slot, false);
        }
    });
}

/// A página do balão mediu o conteúdo: ajusta a altura e, se for o caso, revela.
pub fn balloon_ready(app: &AppHandle, height: f64, id: String) {
    with(app, |inner| {
        inner.balloon_height = height.clamp(40.0, 700.0);
        if inner.open.as_deref() != Some(id.as_str()) || !active(app, inner) {
            return;
        }
        let Some(g) = geometry(app, &inner.slots) else { return };
        if !place_balloon(app, inner, &g) {
            return;
        }
        if inner.balloon_pending.take().is_some() || !inner.balloon_shown {
            inner.balloon_shown = true;
            cloak_slot(app, BALLOON, false);
        }
    });
}

/// A janela em primeiro plano é um chip ou o balão? (clicar puxa o foco pro WebView2 dele)
pub fn owns(app: &AppHandle, foreground: isize) -> bool {
    if foreground == 0 {
        return false;
    }
    let root = win::root(foreground);
    app.state::<Chips>().hwnds.contains(&root)
}

/// Slot clicado → o launcher decide (abrir/fechar balão, ou "+N" → modo agentes).
pub fn click(app: &AppHandle, slot: usize) {
    let s = with(app, |inner| inner.slots.get(slot).cloned());
    if let Some(s) = s {
        let _ = app.emit_to("main", "chip-click", serde_json::json!({ "slot": slot, "id": s.id, "kind": s.kind }));
    }
}
