//! Timers e lembretes: `timer 25m foco`, `lembrar 15:00 reunião`.
//!
//! O timer vira um chip na faixa acima do launcher, com a contagem regressiva; o lembrete só
//! avisa. Os dois terminam na notificação em ilha no topo da tela (island.rs). Ficam salvos em
//! timers.json: sobrevivem a reiniciar o app (o que venceu enquanto ele estava fechado avisa
//! assim que abre).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::item::{Action, Item};

/// O mais longo que aceita (uma semana).
const MAX_SECS: u64 = 7 * 24 * 3600;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Timer {
    pub id: String,
    pub label: String,
    /// Lembrete: só a notificação, sem chip nem contagem.
    pub reminder: bool,
    /// Duração pedida (ms), pra mostrar "Timer de 25 min".
    pub total: u64,
    /// Quando termina (ms desde 1970). Pausado, não vale: o que conta é `paused`.
    pub ends_at: u64,
    /// Pausado: quanto faltava (ms).
    pub paused: Option<u64>,
}

impl Timer {
    pub fn left(&self, now: u64) -> u64 {
        self.paused.unwrap_or_else(|| self.ends_at.saturating_sub(now))
    }
}

pub struct Timers {
    list: Mutex<Vec<Timer>>,
    path: PathBuf,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn setup(app: &AppHandle, config_dir: &Path) {
    let path = config_dir.join("timers.json");
    let list: Vec<Timer> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    app.manage(Timers { list: Mutex::new(list), path });
    let app = app.clone();
    std::thread::spawn(move || loop {
        tick(&app);
        std::thread::sleep(Duration::from_millis(250));
    });
}

fn save(t: &Timers, list: &[Timer]) {
    if let Ok(bytes) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(&t.path, bytes);
    }
}

/// Muda a lista, salva e atualiza a faixa de chips.
fn edit(app: &AppHandle, f: impl FnOnce(&mut Vec<Timer>)) {
    {
        let t = app.state::<Timers>();
        let mut list = t.list.lock().unwrap();
        f(&mut list);
        save(&t, &list);
    }
    crate::agent_chips::refresh(app);
}

fn tick(app: &AppHandle) {
    let now = now_ms();
    let fired: Vec<Timer> = {
        let t = app.state::<Timers>();
        let mut list = t.list.lock().unwrap();
        if !list.iter().any(|x| x.paused.is_none() && x.ends_at <= now) {
            return;
        }
        let (done, keep): (Vec<Timer>, Vec<Timer>) =
            list.drain(..).partition(|x| x.paused.is_none() && x.ends_at <= now);
        *list = keep;
        save(&t, &list);
        done
    };
    crate::agent_chips::refresh(app);
    for timer in fired {
        crate::island::notify(app, &timer);
    }
}

/// Timers da faixa de chips (os lembretes não aparecem), do que termina antes pro depois.
pub fn chips(app: &AppHandle) -> Vec<Timer> {
    let now = now_ms();
    let mut out: Vec<Timer> =
        app.state::<Timers>().list.lock().unwrap().iter().filter(|t| !t.reminder).cloned().collect();
    out.sort_by_key(|t| t.left(now));
    out
}

pub fn start(app: &AppHandle, ms: u64, label: &str, reminder: bool) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let now = now_ms();
    let timer = Timer {
        id: format!("timer-{now}-{}", SEQ.fetch_add(1, Ordering::Relaxed)),
        label: label.trim().to_string(),
        reminder,
        total: ms,
        ends_at: now + ms,
        paused: None,
    };
    edit(app, |list| list.push(timer));
}

pub fn toggle_pause(app: &AppHandle, id: &str) {
    let now = now_ms();
    edit(app, |list| {
        if let Some(t) = list.iter_mut().find(|t| t.id == id) {
            match t.paused.take() {
                Some(left) => t.ends_at = now + left,
                None => t.paused = Some(t.ends_at.saturating_sub(now)),
            }
        }
    });
}

pub fn add(app: &AppHandle, id: &str, ms: u64) {
    edit(app, |list| {
        if let Some(t) = list.iter_mut().find(|t| t.id == id) {
            t.total += ms;
            match t.paused.as_mut() {
                Some(left) => *left += ms,
                None => t.ends_at += ms,
            }
        }
    });
}

pub fn cancel(app: &AppHandle, id: &str) {
    edit(app, |list| list.retain(|t| t.id != id));
}

// ---------- texto ----------

/// "25 min", "1 h 30 min", "90 s" → como aparece pra pessoa.
pub fn fmt_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    match (h, m, s) {
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, 0, _) => format!("{h} h"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// Segundos desde a meia-noite, no horário local.
fn local_secs() -> u64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64
}

/// Horário local (HH:MM) daqui a `ms`.
pub fn clock_in(ms: u64) -> String {
    let secs = (local_secs() + (ms + 500) / 1000) % 86400;
    format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// Duração no começo do texto: "25m", "25 min", "1h30", "1h 30m", "90s", "1,5h", "25"
/// (número sozinho = minutos). Devolve os segundos e o resto (o nome do timer).
pub fn parse_duration(s: &str) -> Option<(u64, &str)> {
    let b = s.as_bytes();
    let (mut i, mut total, mut last, mut end) = (0usize, 0f64, 0u64, None::<usize>);
    loop {
        let mut j = i;
        while j < b.len() && b[j] == b' ' {
            j += 1;
        }
        let start = j;
        while j < b.len() && (b[j].is_ascii_digit() || ((b[j] == b'.' || b[j] == b',') && j > start)) {
            j += 1;
        }
        if j == start {
            break;
        }
        let Ok(num) = s[start..j].replace(',', ".").parse::<f64>() else { break };
        let mut k = j;
        while k < b.len() && b[k] == b' ' {
            k += 1;
        }
        let word_start = k;
        while k < b.len() && b[k].is_ascii_alphabetic() {
            k += 1;
        }
        let unit = match s[word_start..k].to_ascii_lowercase().as_str() {
            "h" | "hr" | "hrs" | "hora" | "horas" => 3600,
            "m" | "min" | "mins" | "minuto" | "minutos" => 60,
            "s" | "seg" | "segs" | "sec" | "segundo" | "segundos" => 1,
            _ => 0,
        };
        if unit == 0 {
            // Número sem unidade: minutos, ou o que vem depois da unidade anterior ("1h30").
            let unit = match last {
                3600 => 60,
                60 => 1,
                1 => break,
                _ => 60,
            };
            total += num * unit as f64;
            end = Some(j);
            break;
        }
        if unit >= last && last != 0 {
            break; // "30m 1h": a ordem não faz sentido, o resto é nome
        }
        total += num * unit as f64;
        last = unit;
        end = Some(k);
        i = k;
    }
    let end = end?;
    let secs = total.round() as u64;
    (1..=MAX_SECS).contains(&secs).then(|| (secs, s[end..].trim()))
}

/// Horário no começo do texto: "15:00", "9:30", "às 15:00", "às 15h", "às 15h30".
/// Devolve os segundos até lá (amanhã, se já passou) e o resto.
pub fn parse_clock(s: &str) -> Option<(u64, &str)> {
    let s = s.trim_start();
    let (s, had_at) = match ["às ", "as "].iter().find_map(|p| s.strip_prefix(p)) {
        Some(rest) => (rest.trim_start(), true),
        None => (s, false),
    };
    let b = s.as_bytes();
    let mut j = 0;
    while j < b.len() && b[j].is_ascii_digit() && j < 2 {
        j += 1;
    }
    if j == 0 {
        return None;
    }
    let h: u64 = s[..j].parse().ok()?;
    let sep = b.get(j).copied();
    let (m, end) = match sep {
        Some(b':') => {
            let mm = s.get(j + 1..j + 3)?;
            (mm.parse::<u64>().ok()?, j + 3)
        }
        Some(b'h') if had_at => match s.get(j + 1..j + 3).and_then(|mm| mm.parse::<u64>().ok()) {
            Some(mm) => (mm, j + 3),
            None => (0, j + 1),
        },
        _ => return None,
    };
    if h > 23 || m > 59 || s[end..].chars().next().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let target = h * 3600 + m * 60;
    let now = local_secs();
    let secs = if target > now { target - now } else { target + 86400 - now };
    Some((secs, s[end..].trim()))
}

// ---------- itens da busca ----------

fn new_timer_items(secs: u64, label: &str) -> Vec<Item> {
    let ms = secs * 1000;
    let at = clock_in(ms);
    let dur = fmt_duration(secs);
    let title = if label.is_empty() { format!("Timer de {dur}") } else { format!("Timer de {dur} · {label}") };
    let remind_title =
        if label.is_empty() { format!("Lembrar às {at}") } else { format!("Lembrar \"{label}\" às {at}") };
    vec![
        Item::new("timer", "timer:new", title, Action::Timer { ms, label: label.into(), reminder: false })
            .sub(format!("Termina às {at} · avisa com notificação"))
            .glyph("svg:timer")
            .meta(serde_json::json!({ "alt": "timer:remind" })),
        Item::new("timer", "timer:remind", remind_title, Action::Timer { ms, label: label.into(), reminder: true })
            .sub("Lembrete · só a notificação, sem contagem")
            .glyph("svg:bell"),
    ]
}

fn hint(text: &str, sub: &str, fill: &str) -> Item {
    Item::new("timer", "timer:hint", text, Action::Fill(fill.into())).sub(sub).glyph("svg:timer")
}

/// `timer …`: sem nada, os timers rodando e atalhos; com duração, criar.
pub fn timer_items(app: &AppHandle, rest: &str) -> Vec<Item> {
    if let Some((secs, label)) = parse_duration(rest) {
        return new_timer_items(secs, label);
    }
    if !rest.is_empty() {
        return vec![hint("Quanto tempo?", "Ex.: timer 25m foco · timer 1h30 · timer 90s", "timer ")];
    }
    let now = now_ms();
    let list = app.state::<Timers>().list.lock().unwrap().clone();
    let mut out: Vec<Item> = list
        .iter()
        .map(|t| {
            let name = if t.label.is_empty() { if t.reminder { "Lembrete" } else { "Timer" } } else { &t.label };
            let left = t.left(now);
            let sub = match t.paused {
                Some(_) => format!("Pausado · faltam {}", fmt_duration(left / 1000)),
                None => format!("Termina às {} · faltam {}", clock_in(left), fmt_duration((left + 999) / 1000)),
            };
            Item::new("timer", format!("timer:{}", t.id), format!("Cancelar \"{name}\""), Action::TimerCancel(t.id.clone()))
                .sub(sub)
                .glyph(if t.reminder { "svg:bell" } else { "svg:timer" })
                .confirm()
        })
        .collect();
    for m in [5, 15, 25, 50] {
        out.push(hint(&format!("Timer de {m} min"), "Completa a busca; dá pra pôr um nome depois", &format!("timer {m}m ")));
    }
    out
}

/// `lembrar …`: "lembrar 15:00 reunião" ou "lembrar 10m tirar o bolo".
pub fn remind_items(rest: &str) -> Vec<Item> {
    let parsed = parse_clock(rest).or_else(|| parse_duration(rest));
    let Some((secs, label)) = parsed else {
        return vec![hint("Quando?", "Ex.: lembrar 15:00 reunião · lembrar 10m tirar o bolo", "lembrar ")];
    };
    let ms = secs * 1000;
    let at = clock_in(ms);
    let title = if label.is_empty() { format!("Lembrar às {at}") } else { format!("Lembrar \"{label}\" às {at}") };
    vec![Item::new("timer", "timer:remind", title, Action::Timer { ms, label: label.into(), reminder: true })
        .sub(format!("Lembrete · daqui a {}", fmt_duration(secs)))
        .glyph("svg:bell")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("25m foco"), Some((1500, "foco")));
        assert_eq!(parse_duration("25 min foco"), Some((1500, "foco")));
        assert_eq!(parse_duration("25 foco"), Some((1500, "foco")));
        assert_eq!(parse_duration("1h30"), Some((5400, "")));
        assert_eq!(parse_duration("1h 30m pausa"), Some((5400, "pausa")));
        assert_eq!(parse_duration("90s"), Some((90, "")));
        assert_eq!(parse_duration("1,5h"), Some((5400, "")));
        assert_eq!(parse_duration("2 horas estudo"), Some((7200, "estudo")));
        assert_eq!(parse_duration("foco"), None);
        assert_eq!(parse_duration("0m"), None);
    }

    #[test]
    fn clocks() {
        assert!(parse_clock("15:00 reunião").is_some_and(|(s, r)| s <= 86400 && r == "reunião"));
        assert!(parse_clock("às 9h30 x").is_some_and(|(_, r)| r == "x"));
        assert!(parse_clock("15h x").is_none()); // sem "às" é duração
        assert!(parse_clock("25:00").is_none());
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_duration(1500), "25 min");
        assert_eq!(fmt_duration(5400), "1 h 30 min");
        assert_eq!(fmt_duration(90), "1 min 30 s");
    }
}
