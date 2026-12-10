#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod apps;
mod calc;
mod clipboard;
mod convert;
mod files;
mod icons;
mod item;
mod media;
mod player;
mod plugins;
mod procs;
mod recent;
mod search;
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

const WIDTH: f64 = 680.0;
/// Mantém a página escondida "acordada" (sem throttling do Chromium) para reabrir na hora.
/// Precisa ser igual em todas as janelas: o WebView2 recusa ambientes com flags diferentes.
/// Os três primeiros são os padrões do Tauri. Repetido em tauri.conf.json.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";

// ---------- janela ----------

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

/// Centraliza na horizontal, no terço superior do monitor onde está o mouse.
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
        let y = pos.y + (size.height as f64 * 0.22) as i32;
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
    token: u64,
}

/// Abre o launcher. A janela nunca é escondida de verdade (ver `hide_popup`): ela é ativada
/// ainda invisível ("cloaked") e só então revelada, com o quadro da página já pronto.
fn show(app: &AppHandle, prefill: Option<&str>) {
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

    let token = st.shown.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = w.emit("opened", Opened { prefill, token });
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
                if player::owns(&handle, fg) {
                    refocus(&handle);
                } else {
                    close_on_blur(&handle);
                }
            });
        });
    } else if player::owns(app, fg) {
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
            .title("Configurações do Spotlight")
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
    let clip = match s.clipboard_hotkey.trim() {
        "" => None,
        h => Some(parse_hotkey(h)?),
    };
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.register(main).map_err(|e| format!("Não consegui registrar {}: {e}", s.hotkey))?;
    if let Some(c) = clip {
        gs.register(c).map_err(|e| format!("Não consegui registrar {}: {e}", s.clipboard_hotkey))?;
    }
    *app.state::<AppState>().hotkeys.lock().unwrap() = (main.id(), clip.map(|c| c.id()).unwrap_or(0));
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
    if matches!(action, Action::Open(_) | Action::Shell(_) | Action::System(_)) {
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
        Action::Ai(_) | Action::Fill(_) => Ok(()),
    }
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

#[tauri::command]
fn resize(height: f64, window: WebviewWindow) {
    let _ = window.set_size(LogicalSize::new(WIDTH, height.clamp(40.0, 820.0)));
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings.read().unwrap().clone()
}

#[tauri::command]
fn save_settings(settings: Settings, app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let old = st.settings.read().unwrap().clone();
    if settings.hotkey != old.hotkey || settings.clipboard_hotkey != old.clipboard_hotkey {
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
    for label in ["main", "player"] {
        if let Some(w) = app.get_webview_window(label) {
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
                    let (main, clip) = *app.state::<AppState>().hotkeys.lock().unwrap();
                    if shortcut.id() == main {
                        toggle(app, None);
                    } else if shortcut.id() == clip {
                        toggle(app, Some("cb "));
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let state = AppState::new(app.path().app_config_dir()?, app.path().app_cache_dir()?);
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
            apply_autostart(&handle, settings.autostart);

            let open = MenuItem::with_id(app, "open", open_label(&settings.hotkey), true, None::<&str>)?;
            app.manage(TrayOpen(open.clone()));
            let prefs = MenuItem::with_id(app, "settings", "Configurações…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &prefs, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Spotlight")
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
            media_control, player_hidden
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o app");
}
