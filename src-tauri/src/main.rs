#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_chips;
mod agents;
mod island;
mod timers;
mod ai;
mod apps;
mod calc;
mod clipboard;
mod convert;
mod files;
mod icons;
mod item;
mod layout;
mod media;
mod player;
mod plugins;
mod procs;
mod recent;
mod search;
mod selection;
mod settings;
mod snippets;
mod state;
mod system;
mod usage;
mod util;
mod win;
mod winlist;

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use item::{Action, Item};
use settings::Settings;
use state::AppState;

pub const WIDTH: f64 = 680.0;
/// Mantém a página escondida "acordada" (sem throttling do Chromium) para reabrir na hora.
/// Precisa ser igual em todas as janelas: o WebView2 recusa ambientes com flags diferentes.
/// Os três primeiros são os padrões do Tauri. Repetido em tauri.conf.json.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --process-per-site";

// ---------- janela ----------

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

/// Centraliza no monitor onde está o mouse: a barra de busca fica bem no meio da tela (os
/// resultados crescem pra baixo; chips e balão de agentes, pra cima).
/// Altura lógica da barra de busca (sem resultados), pra centralizar por ela.
const SEARCH_BAR: f64 = 62.0;

fn place(w: &WebviewWindow) {
    let monitor = w
        .cursor_position()
        .ok()
        .and_then(|p| w.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| w.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let (pos, size) = (m.position(), m.size());
        let width = (WIDTH * m.scale_factor()) as i32;
        let x = pos.x + (size.width as i32 - width) / 2;
        let bar = (SEARCH_BAR * m.scale_factor()) as i32;
        let y = pos.y + (size.height as i32 - bar) / 2;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
}

/// Item "Abrir (atalho)" da bandeja, pra atualizar o texto quando o atalho muda.
struct TrayOpen(MenuItem<tauri::Wry>);

fn open_label(hotkey: &str) -> String {
    format!("Abrir ({hotkey})")
}

#[derive(Serialize, Clone)]
struct Opened<'a> {
    prefill: Option<&'a str>,
    /// Texto selecionado na janela anterior (atalho de IA).
    selection: Option<String>,
    token: u64,
}

/// Abre o launcher. A janela nunca é escondida de verdade (ver `hide_popup`): ela é ativada
/// ainda invisível ("cloaked") e só então revelada, com o quadro da página já pronto.
fn show(app: &AppHandle, prefill: Option<&str>) {
    show_with(app, prefill, None);
}

fn show_with(app: &AppHandle, prefill: Option<&str>, selection: Option<String>) {
    let Some(w) = main_window(app) else { return };
    let Ok(hwnd) = w.hwnd() else { return };
    let st = app.state::<AppState>();
    win::cloak(hwnd.0, true);
    place(&w);
    win::prepare_popup(hwnd.0);
    if !w.is_visible().unwrap_or(false) {
        let _ = w.show(); // só no caso de fallback em que a janela foi escondida de verdade
    }
    // Lembra quem tinha o foco, pra devolver ao fechar (colar no lugar certo, por exemplo).
    let previous = win::foreground_window();
    if previous != hwnd.0 as isize {
        st.previous_focus.store(previous, Ordering::SeqCst);
    }
    // Primeiro a janela em primeiro plano, depois o foco do teclado no WebView, e só então revela.
    win::force_foreground(hwnd.0);
    let _ = w.set_focus();
    win::cloak(hwnd.0, false);
    st.open.store(true, Ordering::SeqCst);
    player::start(app);
    agent_chips::show(app);

    let token = st.shown.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = w.emit("opened", Opened { prefill, selection, token });
    watchdog(app.clone(), token);
}

/// Fecha o launcher. `restore_focus`: devolve o foco pra janela anterior (Esc, Enter, atalho);
/// no clique fora o foco já foi pra outro lugar.
fn hide_popup(app: &AppHandle, restore_focus: bool) {
    let st = app.state::<AppState>();
    if !st.open.swap(false, Ordering::SeqCst) {
        return;
    }
    let Some(w) = main_window(app) else { return };
    let Ok(hwnd) = w.hwnd() else { return };
    win::cloak(hwnd.0, true);
    player::hide_now(app);
    agent_chips::hide(app);
    let _ = w.emit("hidden", ());
    if restore_focus && !win::activate(st.previous_focus.load(Ordering::SeqCst)) {
        // Sem janela pra devolver o foco: esconde de verdade, senão o teclado
        // continuaria indo pro launcher invisível.
        let _ = w.hide();
    }
}

/// O launcher perdeu o foco. Clique fora fecha; clique no player não: o WebView2 dele puxa o
/// foco mesmo com a janela marcada como não-ativável, então devolve o foco pro launcher.
fn lost_focus(app: &AppHandle) {
    let fg = win::foreground_window();
    if fg == 0 {
        // No meio da troca de janela ainda não há uma em primeiro plano: olha de novo já já.
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            let fg = win::foreground_window();
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let main = main_window(&handle).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
                if main == Some(fg) {
                    return; // o foco já voltou
                }
                if player::owns(&handle, fg) || agent_chips::owns(&handle, fg) || island::owns(&handle, fg) {
                    refocus(&handle);
                } else {
                    close_on_blur(&handle);
                }
            });
        });
    } else if player::owns(app, fg) || agent_chips::owns(app, fg) || island::owns(app, fg) {
        refocus(app);
    } else {
        close_on_blur(app);
    }
}

fn refocus(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        if let Ok(h) = w.hwnd() {
            win::force_foreground(h.0);
        }
        let _ = w.set_focus();
    }
}

fn close_on_blur(app: &AppHandle) {
    hide_popup(app, false);
    // Atualiza índices agora, com a janela fechada, e não no momento de abrir.
    refresh(app, false);
}

/// Se a página não responder ao "opened" (processo do WebView2 travou ou morreu), recarrega.
fn watchdog(app: AppHandle, token: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let st = app.state::<AppState>();
        if st.ack.load(Ordering::SeqCst) < token && st.shown.load(Ordering::SeqCst) == token {
            if let Some(w) = main_window(&app) {
                eprintln!("página não respondeu; recarregando o WebView");
                let _ = w.reload();
            }
        }
    });
}

/// Atalho de IA: copia a seleção da janela em foco e abre o launcher com ela.
fn open_with_selection(app: &AppHandle) {
    if app.state::<AppState>().open.load(Ordering::SeqCst) {
        hide_popup(app, true);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let sel = selection::capture(&app);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || match sel {
            Some(text) => show_with(&handle, None, Some(text)),
            None => show(&handle, Some("? ")),
        });
    });
}

fn toggle(app: &AppHandle, prefill: Option<&str>) {
    if app.state::<AppState>().open.load(Ordering::SeqCst) {
        hide_popup(app, true);
    } else {
        show(app, prefill);
    }
}

pub fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // No Windows, criar janela dentro de um handler de evento (ex.: menu da bandeja) pode
    // travar o app (aviso da documentação do Tauri): cria a partir de outra thread.
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("settings.html".into()))
            .title("Configurações do FindAll")
            .inner_size(620.0, 720.0)
            .min_inner_size(480.0, 400.0)
            .additional_browser_args(BROWSER_ARGS)
            .center()
            .build();
    });
}

fn apply_effect(w: &WebviewWindow, effect: &str) {
    let fx = match effect {
        "mica" => Some(Effect::Mica),
        "acrylic" => Some(Effect::Acrylic),
        _ => None,
    };
    let _ = match fx {
        Some(fx) => w.set_effects(EffectsBuilder::new().effect(fx).build()),
        None => w.set_effects(None),
    };
}

// ---------- índices ----------

/// Atualiza em background o que estiver vencido (ou tudo, com `force`).
pub fn refresh(app: &AppHandle, force: bool) {
    let st = app.state::<AppState>();
    let (apps_due, files_due, rates_due, recent_due) = {
        let mut r = st.refreshed.lock().unwrap();
        let due = |t: &mut Option<std::time::Instant>, every: Duration| {
            let d = force || t.is_none_or(|x| x.elapsed() >= every);
            if d {
                *t = Some(std::time::Instant::now());
            }
            d
        };
        (
            due(&mut r.apps, Duration::from_secs(120)),
            due(&mut r.files, Duration::from_secs(3600)),
            due(&mut r.rates, Duration::from_secs(6 * 3600)),
            due(&mut r.recent, Duration::from_secs(30)),
        )
    };

    if recent_due {
        let app = app.clone();
        std::thread::spawn(move || {
            let list = recent::scan();
            *app.state::<AppState>().recent.write().unwrap() = list;
        });
    }

    if apps_due {
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<AppState>();
            *st.plugins.write().unwrap() = plugins::load(&st.plugins_dir());
            let quick = apps::scan_start_menu();
            if st.apps.read().unwrap().is_empty() {
                *st.apps.write().unwrap() = quick.clone();
            }
            let all = apps::merge([quick, apps::scan_shell_apps()]);
            *st.apps.write().unwrap() = all.clone();
            // Pré-carrega os ícones pra não piscar a letra na primeira busca.
            for e in &all {
                icons::get(&app, &e.icon_key());
            }
        });
    }
    if files_due {
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<AppState>();
            let folders = st.settings.read().unwrap().folders.clone();
            // Recria o observador antes do scan, pra não perder nada criado durante ele.
            *st.watcher.lock().unwrap() = files::watch(app.clone(), &folders);
            let index = files::build(&folders);
            *st.files.write().unwrap() = index;
        });
    }
    if rates_due {
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<AppState>();
            let fresh = st.rates.read().unwrap().as_ref().is_some_and(|r| util::now() - r.fetched_at < 6 * 3600);
            if !fresh || force {
                if let Some(r) = convert::Rates::fetch(&st.rates_path()) {
                    *st.rates.write().unwrap() = Some(r);
                }
            }
        });
    }
}

// ---------- configurações ----------

fn parse_hotkey(s: &str) -> Result<Shortcut, String> {
    s.parse::<Shortcut>().map_err(|e| format!("Atalho inválido \"{s}\": {e}"))
}

fn apply_hotkeys(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let main = parse_hotkey(&s.hotkey)?;
    let optional = |h: &str| match h.trim() {
        "" => Ok(None),
        h => parse_hotkey(h).map(Some),
    };
    let clip = optional(&s.clipboard_hotkey)?;
    let ai = optional(&s.ai_hotkey)?;
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.register(main).map_err(|e| format!("Não consegui registrar {}: {e}", s.hotkey))?;
    if let Some(c) = clip {
        gs.register(c).map_err(|e| format!("Não consegui registrar {}: {e}", s.clipboard_hotkey))?;
    }
    if let Some(c) = ai {
        gs.register(c).map_err(|e| format!("Não consegui registrar {}: {e}", s.ai_hotkey))?;
    }
    let id = |k: Option<Shortcut>| k.map(|k| k.id()).unwrap_or(0);
    *app.state::<AppState>().hotkeys.lock().unwrap() = (main.id(), id(clip), id(ai));
    Ok(())
}

fn apply_autostart(app: &AppHandle, on: bool) {
    // Em dev não registra o exe de debug no início do Windows.
    if cfg!(debug_assertions) {
        return;
    }
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    let _ = if on { al.enable() } else { al.disable() };
}

// ---------- comandos chamados pelo front ----------

#[tauri::command]
async fn query(text: String, app: AppHandle) -> Vec<Item> {
    tauri::async_runtime::spawn_blocking(move || search::search(&app, &text))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn icon(key: String, app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || icons::get(&app, &key)).await.ok().flatten()
}

#[tauri::command]
async fn execute(id: String, action: Action, modifier: Option<String>, app: AppHandle) -> Result<(), String> {
    let modifier = modifier.unwrap_or_default();
    hide_popup(&app, true);
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || run_action(&worker, &id, action, &modifier))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    if let Err(e) = &result {
        show(&app, None);
        let _ = app.emit("toast", e);
    }
    result
}

fn run_action(app: &AppHandle, id: &str, action: Action, modifier: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    if matches!(action, Action::Open(_) | Action::Shell(_) | Action::System(_) | Action::Snippet(_) | Action::Arrange { .. }) {
        st.usage.lock().unwrap().bump(id);
    }
    match action {
        Action::Open(target) => match modifier {
            "admin" => win::shell_execute(&target, Some("runas")),
            "folder" => win::reveal(&target),
            _ => win::shell_execute(&target, None),
        },
        Action::Shell(app_id) => win::shell_execute(&format!(r"shell:AppsFolder\{app_id}"), None),
        Action::Copy(text) => clipboard::set(&text),
        Action::Paste(text) => {
            clipboard::set(&text)?;
            if modifier != "copy" {
                // Dá tempo da janela anterior recuperar o foco.
                std::thread::sleep(Duration::from_millis(150));
                win::send_paste();
            }
            Ok(())
        }
        Action::Run(cmd) => win::run_in_terminal(&cmd),
        Action::System(cmd) => system::run(app, &cmd),
        Action::Kill(name) => win::kill_image(&name),
        Action::Window(hwnd) => win::focus_window(hwnd),
        Action::Snippet(raw) => {
            let (text, back) = snippets::render(&raw);
            clipboard::set(&text)?;
            if modifier != "copy" {
                std::thread::sleep(Duration::from_millis(150));
                win::send_paste();
                win::send_left(back);
            }
            Ok(())
        }
        Action::Arrange { hwnd, how } => {
            let target = if hwnd == 0 { st.previous_focus.load(Ordering::SeqCst) as i64 } else { hwnd };
            win::arrange(target, &how)?;
            if hwnd != 0 && how != "minimize" {
                win::focus_window(hwnd)?;
            }
            Ok(())
        }
        Action::CloseWindow(hwnd) => win::close_window(hwnd),
        Action::OpenWith(path) => win::open_with(&path),
        Action::Properties(path) => win::properties(&path),
        Action::Trash(path) => win::trash(&path),
        Action::TerminalAt(path) => win::terminal_at(&path),
        Action::Rename { path, name } => win::rename(&path, &name),
        Action::Agent(id) => agents::focus(app, &id),
        Action::KillPid(pid) => {
            win::kill_tree(pid);
            Ok(())
        }
        Action::Timer { ms, label, reminder } => {
            timers::start(app, ms, &label, reminder);
            Ok(())
        }
        Action::TimerCancel(id) => {
            timers::cancel(app, &id);
            Ok(())
        }
        Action::Ai(_) | Action::Fill(_) => Ok(()),
    }
}

/// Fixa/desafixa um item (sem fechar o launcher). Devolve o estado novo.
#[tauri::command]
fn toggle_pin(id: String, app: AppHandle) -> bool {
    app.state::<AppState>().usage.lock().unwrap().toggle_pin(&id)
}

#[tauri::command]
fn agents_rows(app: AppHandle) -> Vec<agents::Row> {
    agents::rows(&app)
}

#[tauri::command]
fn agent_focus(id: String, app: AppHandle) -> Result<(), String> {
    agents::focus(&app, &id)
}

#[tauri::command]
async fn agent_dismiss(id: String, app: AppHandle) {
    agents::dismiss(&app, &id);
}

#[tauri::command]
fn forget_clip(text: String, app: AppHandle) {
    clipboard::forget(&mut app.state::<AppState>().clipboard.lock().unwrap(), &text);
}

/// Conteúdo de um arquivo de texto pequeno, para mandar junto da pergunta à IA.
#[tauri::command]
fn read_text(path: String) -> Result<String, String> {
    const MAX: u64 = 200_000;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err("É uma pasta".into());
    }
    if meta.len() > MAX {
        return Err("Arquivo grande demais para mandar à IA (máx. 200 KB)".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err("Não é um arquivo de texto".into());
    }
    String::from_utf8(bytes).or_else(|e| {
        // Arquivos antigos do Windows costumam ser Latin-1.
        Ok(e.into_bytes().iter().map(|&b| b as char).collect())
    })
}

#[tauri::command]
fn ask(id: u32, prompt: String, session: Option<String>, app: AppHandle) -> Result<String, String> {
    ai::ask(&app, id, prompt, session)
}

#[tauri::command]
fn ack(token: u64, app: AppHandle) {
    app.state::<AppState>().ack.fetch_max(token, Ordering::SeqCst);
}

#[tauri::command]
fn ai_cancel(app: AppHandle) {
    app.state::<AppState>().ai.cancel();
}

#[tauri::command]
fn hide(app: AppHandle) {
    hide_popup(&app, true);
}

/// A janela acompanha a altura do conteúdo, sem passar da barra de tarefas (o launcher fica
/// no meio da tela; embaixo dele ainda vem o player). Devolve a altura máxima, pra página
/// limitar a lista (que então rola).
#[tauri::command]
fn resize(height: f64, window: WebviewWindow, app: AppHandle) -> f64 {
    let max = (|| {
        let h = window.hwnd().ok()?.0;
        let scale = window.scale_factor().ok()?;
        let ((_, top, _, _), _) = win::client_frame(h)?;
        let bottom = win::work_bottom(h)?;
        Some((bottom - top) as f64 / scale - player::space_below(&app) - MARGIN_BELOW)
    })()
    .unwrap_or(820.0)
    .clamp(120.0, 820.0);
    let _ = window.set_size(LogicalSize::new(WIDTH, height.clamp(40.0, max)));
    max
}

/// O app se chamava Spotlight (com.spotlight.launcher): na primeira vez como FindAll, traz
/// configurações, snippets, fixados, timers e plugins da pasta antiga. O cache não vem (se refaz).
fn migrate_config(new: &std::path::Path) {
    let Some(old) = new.parent().map(|p| p.join("com.spotlight.launcher")) else { return };
    if new.exists() || !old.is_dir() {
        return;
    }
    if std::fs::rename(&old, new).is_ok() {
        return;
    }
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let dest = to.join(e.file_name());
            if e.file_type()?.is_dir() {
                copy(&e.path(), &dest)?;
            } else {
                std::fs::copy(e.path(), dest)?;
            }
        }
        Ok(())
    }
    let _ = copy(&old, new);
}

/// Folga entre o fim do launcher (ou do player) e a barra de tarefas.
const MARGIN_BELOW: f64 = 12.0;

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings.read().unwrap().clone()
}

#[tauri::command]
fn save_settings(settings: Settings, app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let old = st.settings.read().unwrap().clone();
    if settings.hotkey != old.hotkey
        || settings.clipboard_hotkey != old.clipboard_hotkey
        || settings.ai_hotkey != old.ai_hotkey
    {
        if let Err(e) = apply_hotkeys(&app, &settings) {
            let _ = apply_hotkeys(&app, &old);
            return Err(e);
        }
    }
    settings.save(&st.settings_path()).map_err(|e| e.to_string())?;
    *st.settings.write().unwrap() = settings.clone();
    if settings.hotkey != old.hotkey {
        let _ = app.state::<TrayOpen>().0.set_text(open_label(&settings.hotkey));
    }
    if settings.autostart != old.autostart {
        apply_autostart(&app, settings.autostart);
    }
    if settings.agents_bar != old.agents_bar {
        agent_chips::update(&app, &agents::rows(&app));
    }
    let labels = ["main", "player"].map(String::from).into_iter().chain(agent_chips::labels()).chain(island::labels());
    for label in labels {
        if let Some(w) = app.get_webview_window(&label) {
            apply_effect(&w, &settings.effect);
        }
    }
    if settings.folders != old.folders {
        st.refreshed.lock().unwrap().files = None;
        refresh(&app, false);
    }
    let _ = app.emit("settings-changed", &settings);
    Ok(())
}

#[derive(Serialize)]
struct Info {
    clis: Vec<ai::Cli>,
    everything: bool,
    plugins_dir: String,
    plugins: Vec<String>,
    apps: usize,
    files: usize,
}

#[tauri::command]
fn app_info(app: AppHandle) -> Info {
    let st = app.state::<AppState>();
    let info = Info {
        clis: st.ai.clis.read().unwrap().clone(),
        everything: files::everything_path().is_some(),
        plugins_dir: st.plugins_dir().to_string_lossy().into_owned(),
        plugins: st.plugins.read().unwrap().iter().map(|p| format!("{} ({})", p.name, p.keyword)).collect(),
        apps: st.apps.read().unwrap().len(),
        files: st.files.read().unwrap().len(),
    };
    info
}

#[tauri::command]
async fn media_control(action: String, app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        media::control(&action)?;
        // O app leva um instante pra publicar o estado novo (faixa, play/pause).
        std::thread::sleep(Duration::from_millis(250));
        player::tick(&app);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn player_hidden(hidden: bool, app: AppHandle) {
    player::set_hidden(&app, hidden);
    agent_chips::set_hidden(&app, hidden);
}

// Comandos da faixa de agentes: async pra rodar fora da thread principal (o estado dos chips
// tem um lock que o observador de agentes também usa).
#[tauri::command]
async fn chips_state(open: Option<String>, focused: Option<usize>, action: usize, app: AppHandle) {
    agent_chips::set_state(&app, open, focused, action);
}

#[tauri::command]
async fn chip_ready(slot: usize, app: AppHandle) {
    agent_chips::chip_ready(&app, slot);
}

#[tauri::command]
async fn chip_click(slot: usize, app: AppHandle) {
    agent_chips::click(&app, slot);
}

#[tauri::command]
async fn balloon_ready(height: f64, id: String, app: AppHandle) {
    agent_chips::balloon_ready(&app, height, id);
}

/// Clique (ou hover) numa ação do balão: quem executa é o launcher.
#[tauri::command]
async fn balloon_action(index: usize, run: bool, app: AppHandle) {
    let _ = app.emit_to("main", "chip-action", serde_json::json!({ "index": index, "run": run }));
}

// Timers (chips e balão). Assíncronos: mexem na faixa, que move janelas.
#[tauri::command]
async fn timer_toggle(id: String, app: AppHandle) {
    timers::toggle_pause(&app, &id);
}

#[tauri::command]
async fn timer_add(id: String, ms: u64, app: AppHandle) {
    timers::add(&app, &id, ms);
}

#[tauri::command]
async fn timer_cancel(id: String, app: AppHandle) {
    timers::cancel(&app, &id);
}

// Notificação em ilha.
#[tauri::command]
async fn island_ready(slot: usize, id: String, app: AppHandle) {
    island::ready(&app, slot, id);
}

#[tauri::command]
async fn island_compact(slot: usize, compact: bool, width: f64, app: AppHandle) {
    island::set_compact(&app, slot, compact, width);
}

#[tauri::command]
async fn island_action(slot: usize, what: String, app: AppHandle) {
    island::action(&app, slot, &what);
}

#[tauri::command]
fn run_system(cmd: String, app: AppHandle) -> Result<(), String> {
    system::run(&app, &cmd)
}

// ---------- inicialização ----------

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app, None)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let (main, clip, ai) = *app.state::<AppState>().hotkeys.lock().unwrap();
                    let id = shortcut.id();
                    if id == main {
                        toggle(app, None);
                    } else if id == clip {
                        toggle(app, Some("cb "));
                    } else if id == ai {
                        open_with_selection(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app.path().app_config_dir()?;
            migrate_config(&config_dir);
            let state = AppState::new(config_dir, app.path().app_cache_dir()?);
            plugins::ensure_example(&state.plugins_dir());
            app.manage(state);
            let settings = handle.state::<AppState>().settings.read().unwrap().clone();

            if let Err(e) = apply_hotkeys(&handle, &settings) {
                eprintln!("{e}");
            }
            if let Some(w) = main_window(&handle) {
                apply_effect(&w, &settings.effect);
                if let Ok(hwnd) = w.hwnd() {
                    win::round_corners(hwnd.0);
                    win::prepare_popup(hwnd.0);
                    // Fica "mostrada" desde o início, só que invisível: o WebView2 já desenha
                    // e a primeira abertura também não pisca.
                    win::cloak(hwnd.0, true);
                    let _ = w.show();
                }
            }
            player::setup(&handle, &settings.effect)?;
            agent_chips::setup(&handle, &settings.effect)?;
            island::setup(&handle, &settings.effect)?;
            timers::setup(&handle, &handle.path().app_config_dir()?);
            agents::watch(handle.clone());
            apply_autostart(&handle, settings.autostart);

            let open = MenuItem::with_id(app, "open", open_label(&settings.hotkey), true, None::<&str>)?;
            app.manage(TrayOpen(open.clone()));
            let prefs = MenuItem::with_id(app, "settings", "Configurações…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &prefs, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("FindAll")
                .menu(&menu)
                .on_menu_event(|app, e| match e.id().as_ref() {
                    "open" => show(app, None),
                    "settings" => open_settings(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            clipboard::watch(handle.clone());
            let detector = handle.clone();
            std::thread::spawn(move || {
                *detector.state::<AppState>().ai.clis.write().unwrap() = ai::detect();
            });
            refresh(&handle, true);
            Ok(())
        })
        .on_window_event(|w, e| {
            if w.label() == "main" {
                if let WindowEvent::Resized(_) = e {
                    player::follow(w.app_handle());
                }
                if let WindowEvent::Focused(false) = e {
                    lost_focus(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            query, icon, execute, ask, ack, ai_cancel, hide, resize, get_settings, save_settings, app_info, run_system,
            media_control, player_hidden, toggle_pin, forget_clip, read_text,
            agents_rows, agent_focus, agent_dismiss, chips_state, chip_ready, chip_click,
            balloon_ready, balloon_action, timer_toggle, timer_add, timer_cancel, island_ready, island_compact,
            island_action
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o app");
}
