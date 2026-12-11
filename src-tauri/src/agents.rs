//! Agentes de IA rodando na máquina (Claude Code e Codex): o que cada um está fazendo,
//! quem está esperando você e quem acabou de terminar.
//!
//! Lê o que as próprias CLIs gravam em disco. Não é uma API oficial: se o formato mudar,
//! o agente só aparece com menos detalhes (ou some), sem quebrar nada.
//! - Claude Code: `~/.claude/sessions/<pid>.json` (status) e a conversa em
//!   `~/.claude/projects/<pasta>/<sessão>.jsonl` (última ferramenta usada).
//! - Codex: `~/.codex/sessions/AAAA/MM/DD/rollout-*.jsonl`.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fuzzy_matcher::skim::SkimMatcherV2;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::item::{fuzzy, Action, Item};
use crate::state::AppState;
use crate::util::fold;
use crate::win;

/// Aviso de "terminou" some sozinho depois disso.
const NOTICE_TTL_MS: u64 = 15 * 60 * 1000;
/// Turnos mais curtos que isso não geram aviso de "terminou".
const MIN_BUSY_MS: u64 = 4000;

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Agent {
    /// "claude:<sessão>" ou "codex:<sessão>".
    pub id: String,
    pub cli: &'static str,
    pub session: String,
    pub pid: u32,
    pub name: String,
    /// Nome da pasta do projeto.
    pub project: String,
    pub cwd: String,
    /// busy | waiting | idle
    pub status: &'static str,
    pub waiting_for: Option<String>,
    /// O que está fazendo agora ("Editando main.rs").
    pub activity: Option<String>,
    /// Últimas atividades (até 3), da mais nova para a mais velha.
    pub recent: Vec<Activity>,
    /// O que pediu, quando está esperando você.
    pub question: Option<String>,
    /// Desde quando está nesse status (ms desde 1970).
    pub since: u64,
    /// Janela do terminal onde o agente roda (0 = não achou).
    pub hwnd: i64,
}

/// Linha da barra de agentes.
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Row {
    #[serde(flatten)]
    pub agent: Agent,
    /// "done" quando terminou há pouco e você ainda não viu.
    pub notice: Option<&'static str>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default())
}

fn claude_dir() -> PathBuf {
    std::env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|_| home().join(".claude"))
}

fn codex_dir() -> PathBuf {
    std::env::var("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".codex"))
}

fn folder_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
}

fn short(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        one
    } else {
        format!("{}…", one.chars().take(max - 1).collect::<String>())
    }
}

/// Fim de um arquivo (as últimas `bytes`), em linhas completas.
fn tail_lines(path: &Path, bytes: u64) -> Vec<String> {
    let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(bytes);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0); // primeira linha provavelmente cortada no meio
    }
    lines
}

/// "Editando main.rs", "Rodando os testes"… a partir de uma chamada de ferramenta.
fn tool_label(name: &str, input: &Value) -> String {
    let s = |k: &str| input[k].as_str().unwrap_or("");
    let file = |k: &str| folder_name(s(k));
    match name {
        "Bash" | "PowerShell" | "shell" | "local_shell" | "exec_command" => {
            let desc = s("description");
            if !desc.is_empty() {
                return short(desc, 70);
            }
            let cmd = match &input["command"] {
                Value::String(c) => c.clone(),
                Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                _ => s("cmd").to_string(),
            };
            format!("Rodando {}", short(&cmd, 60))
        }
        "Read" => format!("Lendo {}", file("file_path")),
        "Edit" | "MultiEdit" => format!("Editando {}", file("file_path")),
        "Write" => format!("Escrevendo {}", file("file_path")),
        "NotebookEdit" => format!("Editando {}", file("notebook_path")),
        "apply_patch" => "Editando arquivos".into(),
        "Grep" | "Glob" => format!("Buscando {}", short(s("pattern"), 50)),
        "WebFetch" | "WebSearch" | "web_search" => "Pesquisando na web".into(),
        "Agent" | "Task" => format!("Subagente: {}", short(s("description"), 50)),
        "TodoWrite" | "update_plan" => "Atualizando o plano".into(),
        n if n.starts_with("mcp__") => format!("Usando {}", n.rsplit("__").next().unwrap_or(n)),
        n => format!("Usando {n}"),
    }
}

// ---------- Claude Code ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionFile {
    pid: u32,
    session_id: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    waiting_for: Option<String>,
    #[serde(default)]
    status_updated_at: u64,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    proc_start: Option<String>,
}

/// O que dá pra saber lendo o fim da conversa.
#[derive(Clone, Default)]
struct Detail {
    /// O que está fazendo agora.
    activity: Option<String>,
    /// Últimas atividades, da mais nova para a mais velha.
    recent: Vec<Activity>,
    /// O que o agente pediu, se estiver esperando (pergunta ou permissão).
    question: Option<String>,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Activity {
    pub text: String,
    /// Quando (ms desde 1970; 0 = desconhecido).
    pub at: u64,
}

/// "2026-12-10T14:28:49.782Z" → ms desde 1970.
fn iso_ms(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, mi, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let ms = if s.as_bytes().get(19) == Some(&b'.') { n(20, 23).unwrap_or(0) } else { 0 };
    // Dias desde 1970-01-01 (algoritmo "days from civil").
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(((days * 86400 + h * 3600 + mi * 60 + sec) * 1000) + ms).ok()
}

/// O texto do pedido que o agente está esperando você responder.
fn question_for(name: &str, input: &Value) -> String {
    let s = |k: &str| input[k].as_str().unwrap_or("");
    match name {
        "AskUserQuestion" => {
            let q = &input["questions"][0];
            let mut text = q["question"].as_str().unwrap_or("Tem uma pergunta para você").to_string();
            let opts: Vec<&str> = q["options"].as_array().into_iter().flatten().filter_map(|o| o["label"].as_str()).collect();
            if !opts.is_empty() {
                text.push_str(&format!(" ({})", opts.join(" / ")));
            }
            short(&text, 280)
        }
        "ExitPlanMode" => "Quer aprovar o plano?".into(),
        "Bash" | "PowerShell" => format!("Pede permissão para rodar: {}", short(s("command"), 220)),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => {
            format!("Pede permissão para editar {}", folder_name(if s("file_path").is_empty() { s("notebook_path") } else { s("file_path") }))
        }
        "WebFetch" => format!("Pede permissão para abrir {}", short(s("url"), 160)),
        n => format!("Pede permissão para: {}", tool_label(n, input)),
    }
}

fn claude_detail(transcript: &Path) -> Detail {
    let mut d = Detail::default();
    for line in tail_lines(transcript, 160 * 1024).iter().rev() {
        if d.recent.len() >= 3 {
            break;
        }
        if !line.contains("\"assistant\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] != "assistant" {
            continue;
        }
        let Some(blocks) = v["message"]["content"].as_array() else { continue };
        let at = v["timestamp"].as_str().and_then(iso_ms).unwrap_or(0);
        if d.activity.is_none() {
            d.activity = if let Some(t) = blocks.iter().rev().find(|b| b["type"] == "tool_use") {
                let name = t["name"].as_str().unwrap_or("?");
                d.question = Some(question_for(name, &t["input"]));
                Some(tool_label(name, &t["input"]))
            } else if blocks.iter().any(|b| b["type"] == "text") {
                Some("Escrevendo a resposta".into())
            } else if blocks.iter().any(|b| b["type"] == "thinking") {
                Some("Pensando".into())
            } else {
                None
            };
        }
        for t in blocks.iter().rev().filter(|b| b["type"] == "tool_use") {
            if d.recent.len() < 3 {
                d.recent.push(Activity { text: tool_label(t["name"].as_str().unwrap_or("?"), &t["input"]), at });
            }
        }
    }
    d
}

fn waiting_label(raw: &str) -> String {
    let l = raw.to_lowercase();
    if l.contains("permission") {
        "permissão".into()
    } else if l.contains("dialog") || l.contains("question") {
        "pergunta na tela".into()
    } else {
        raw.to_string()
    }
}

// ---------- Codex ----------

/// Status e atividade a partir do fim do arquivo da sessão.
fn codex_state(path: &Path) -> (&'static str, Detail) {
    let lines = tail_lines(path, 96 * 1024);
    let mut status = None;
    let mut activity = None;
    let mut recent = Vec::new();
    for line in lines.iter().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let p = &v["payload"];
        let kind = p["type"].as_str().unwrap_or("");
        if status.is_none() && v["type"] == "event_msg" {
            status = match kind {
                k if k.contains("approval") => Some("waiting"),
                "task_complete" | "turn_complete" | "turn_aborted" | "shutdown_complete" => Some("idle"),
                "task_started" | "turn_started" => Some("busy"),
                _ => None,
            };
        }
        if activity.is_none() && v["type"] == "response_item" {
            activity = match kind {
                "function_call" | "custom_tool_call" | "local_shell_call" => {
                    let name = p["name"].as_str().unwrap_or(kind);
                    let args = p["arguments"]
                        .as_str()
                        .and_then(|a| serde_json::from_str::<Value>(a).ok())
                        .unwrap_or_else(|| p["action"].clone());
                    Some(tool_label(name, &args))
                }
                "message" if p["role"] == "assistant" => Some("Escrevendo a resposta".into()),
                "reasoning" => Some("Pensando".into()),
                _ => None,
            };
        }
        if v["type"] == "response_item" && recent.len() < 3 {
            if let "function_call" | "custom_tool_call" | "local_shell_call" = kind {
                let name = p["name"].as_str().unwrap_or(kind);
                let args = p["arguments"]
                    .as_str()
                    .and_then(|a| serde_json::from_str::<Value>(a).ok())
                    .unwrap_or_else(|| p["action"].clone());
                let at = v["timestamp"].as_str().and_then(iso_ms).unwrap_or(0);
                recent.push(Activity { text: tool_label(name, &args), at });
            }
        }
        if status.is_some() && activity.is_some() && recent.len() >= 3 {
            break;
        }
    }
    (status.unwrap_or("busy"), Detail { activity, recent, question: None })
}

struct CodexMeta {
    session: String,
    cwd: String,
    interactive: bool,
}

fn codex_meta(path: &Path) -> Option<CodexMeta> {
    use std::io::BufRead;
    let f = std::fs::File::open(path).ok()?;
    let mut first = String::new();
    std::io::BufReader::new(f).read_line(&mut first).ok()?;
    let v: Value = serde_json::from_str(&first).ok()?;
    let p = &v["payload"];
    let cwd = p["cwd"].as_str().unwrap_or("").to_string();
    let exec = p["source"] == "exec" || p["originator"].as_str().is_some_and(|o| o.contains("exec"));
    Some(CodexMeta {
        session: p["id"].as_str().or(p["session_id"].as_str()).unwrap_or("").to_string(),
        interactive: !exec && !cwd.contains("findall-ai"),
        cwd,
    })
}

/// Arquivos de sessão do Codex mexidos nas últimas horas, do mais novo para o mais velho.
fn codex_recent_rollouts() -> Vec<(PathBuf, SystemTime)> {
    let root = codex_dir().join("sessions");
    let newest_dirs = |p: &Path, n: usize| -> Vec<PathBuf> {
        let mut d: Vec<PathBuf> = std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        d.sort();
        d.into_iter().rev().take(n).collect()
    };
    let mut days = Vec::new();
    for y in newest_dirs(&root, 1) {
        for m in newest_dirs(&y, 2) {
            days.extend(newest_dirs(&m, 2));
        }
    }
    let cutoff = SystemTime::now() - Duration::from_secs(12 * 3600);
    let mut files: Vec<(PathBuf, SystemTime)> = days
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?;
            (t > cutoff && e.file_name().to_string_lossy().ends_with(".jsonl")).then(|| (e.path(), t))
        })
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1));
    files
}

// ---------- varredura ----------

#[derive(Default)]
pub struct Scanner {
    /// sessão → arquivo da conversa do Claude.
    transcripts: HashMap<String, PathBuf>,
    /// arquivo → (data de modificação, detalhes), pra não reler o que não mudou.
    detail: HashMap<PathBuf, (SystemTime, Detail)>,
    codex_meta: HashMap<PathBuf, Option<CodexMetaCached>>,
}

#[derive(Clone)]
struct CodexMetaCached {
    session: String,
    cwd: String,
}

impl Scanner {
    fn transcript(&mut self, session: &str) -> Option<PathBuf> {
        if let Some(p) = self.transcripts.get(session).filter(|p| p.is_file()) {
            return Some(p.clone());
        }
        let file = format!("{session}.jsonl");
        let found = std::fs::read_dir(claude_dir().join("projects"))
            .ok()?
            .flatten()
            .map(|e| e.path().join(&file))
            .find(|p| p.is_file())?;
        self.transcripts.insert(session.to_string(), found.clone());
        Some(found)
    }

    fn cached_detail(&mut self, path: &Path) -> Detail {
        let Ok(mtime) = std::fs::metadata(path).and_then(|m| m.modified()) else { return Detail::default() };
        if let Some((t, d)) = self.detail.get(path) {
            if *t == mtime {
                return d.clone();
            }
        }
        let d = claude_detail(path);
        self.detail.insert(path.to_path_buf(), (mtime, d.clone()));
        d
    }

    pub fn scan(&mut self) -> Vec<Agent> {
        let procs = win::process_table();
        let by_pid: HashMap<u32, &win::ProcInfo> = procs.iter().map(|p| (p.pid, p)).collect();
        let me = std::process::id();
        // Janela de cada processo (pra achar o terminal subindo pelos pais).
        let windows: HashMap<u32, i64> = win::list_windows().into_iter().rev().map(|w| (w.pid, w.hwnd)).collect();
        let window_of = |pid: u32| -> i64 {
            let mut cur = pid;
            for _ in 0..12 {
                if let Some(&h) = windows.get(&cur) {
                    return h;
                }
                match by_pid.get(&cur) {
                    Some(p) if p.parent != 0 && p.parent != cur => cur = p.parent,
                    _ => break,
                }
            }
            0
        };
        let ours = |pid: u32| -> bool {
            let mut cur = pid;
            for _ in 0..12 {
                if cur == me {
                    return true;
                }
                match by_pid.get(&cur) {
                    Some(p) if p.parent != 0 && p.parent != cur => cur = p.parent,
                    _ => return false,
                }
            }
            false
        };

        let mut out = Vec::new();

        // Claude Code
        let files = std::fs::read_dir(claude_dir().join("sessions")).into_iter().flatten().flatten();
        for e in files {
            if e.path().extension().is_none_or(|x| x != "json") {
                continue;
            }
            let Some(s) = std::fs::read_to_string(e.path()).ok().and_then(|t| serde_json::from_str::<SessionFile>(&t).ok())
            else {
                continue;
            };
            if !by_pid.contains_key(&s.pid) || ours(s.pid) || (!s.kind.is_empty() && s.kind != "interactive") {
                continue;
            }
            // PID reaproveitado por outro processo depois que a sessão fechou?
            if let Some(start) = s.proc_start.as_deref().and_then(|p| p.parse::<u64>().ok()) {
                if win::process_start(s.pid).is_some_and(|real| real != start) {
                    continue;
                }
            }
            let status = match s.status.as_str() {
                "busy" => "busy",
                "waiting" => "waiting",
                _ => "idle",
            };
            let detail = self.transcript(&s.session_id).map(|t| self.cached_detail(&t)).unwrap_or_default();
            let project = folder_name(&s.cwd);
            out.push(Agent {
                id: format!("claude:{}", s.session_id),
                cli: "claude",
                name: if s.name.is_empty() { project.clone() } else { s.name },
                project,
                cwd: s.cwd,
                status,
                waiting_for: s.waiting_for.filter(|_| status == "waiting").map(|w| waiting_label(&w)),
                activity: if status == "idle" { None } else { detail.activity },
                recent: detail.recent,
                question: if status == "waiting" { detail.question } else { None },
                since: if s.status_updated_at > 0 { s.status_updated_at } else { s.updated_at },
                hwnd: window_of(s.pid),
                pid: s.pid,
                session: s.session_id,
            });
        }

        // Codex: processos interativos x sessões mexidas por último (o Codex não diz qual é qual).
        let mut running: Vec<u32> = procs
            .iter()
            .filter(|p| p.exe == "codex.exe" && !ours(p.pid))
            .filter(|p| by_pid.get(&p.parent).is_none_or(|parent| parent.exe != "codex.exe"))
            .map(|p| p.pid)
            .collect();
        if !running.is_empty() {
            running.sort_by_key(|&pid| std::cmp::Reverse(win::process_start(pid).unwrap_or(0)));
            let mut seen = HashSet::new();
            let mut sessions = Vec::new();
            for (path, _) in codex_recent_rollouts() {
                if sessions.len() >= running.len() {
                    break;
                }
                let meta = self
                    .codex_meta
                    .entry(path.clone())
                    .or_insert_with(|| {
                        codex_meta(&path).filter(|m| m.interactive).map(|m| CodexMetaCached { session: m.session, cwd: m.cwd })
                    })
                    .clone();
                if let Some(m) = meta {
                    if seen.insert(m.session.clone()) {
                        sessions.push((path, m));
                    }
                }
            }
            for (pid, (path, m)) in running.into_iter().zip(sessions) {
                let (status, detail) = codex_state(&path);
                let since = std::fs::metadata(&path)
                    .and_then(|x| x.modified())
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or_else(now_ms);
                let project = folder_name(&m.cwd);
                out.push(Agent {
                    id: format!("codex:{}", m.session),
                    cli: "codex",
                    name: format!("Codex · {project}"),
                    project,
                    cwd: m.cwd,
                    status,
                    waiting_for: (status == "waiting").then(|| "aprovação".to_string()),
                    activity: if status == "idle" { None } else { detail.activity },
                    recent: detail.recent,
                    question: None,
                    since,
                    hwnd: window_of(pid),
                    pid,
                    session: m.session,
                });
            }
        }

        // Esperando você primeiro, depois trabalhando, depois parados; dentro, o mais recente.
        let rank = |s: &str| match s {
            "waiting" => 0,
            "busy" => 1,
            _ => 2,
        };
        #[cfg(debug_assertions)]
        {
            let (fakes, only) = fake_agents();
            if only {
                out.clear();
            }
            out.extend(fakes);
        }
        out.sort_by(|a, b| rank(a.status).cmp(&rank(b.status)).then(b.since.cmp(&a.since)));
        out
    }
}

/// Só em desenvolvimento: `fake-agents.json` na pasta de configuração com um número N cria
/// N agentes de mentira (esperando, trabalhando e parados), pra testar a interface.
/// "N!" mostra só os de mentira (esconde os de verdade).
#[cfg(debug_assertions)]
fn fake_agents() -> (Vec<Agent>, bool) {
    let Ok(appdata) = std::env::var("APPDATA") else { return (Vec::new(), false) };
    let path = Path::new(&appdata).join("com.findall.launcher").join("fake-agents.json");
    let Ok(raw) = std::fs::read_to_string(path) else { return (Vec::new(), false) };
    let raw = raw.trim();
    let only = raw.ends_with('!');
    let Ok(n) = raw.trim_end_matches('!').parse::<usize>() else { return (Vec::new(), false) };
    const NAMES: [&str; 6] = ["Refatorar login", "Corrigir testes do checkout", "api-gateway", "Migrar banco", "Docs da API", "Revisar PR 214"];
    const PROJECTS: [&str; 6] = ["plataforma", "loja", "gateway", "backend", "api", "findall"];
    static START: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let now = *START.get_or_init(now_ms); // fixo: senão a lista "muda" a cada segundo
    let list = (0..n)
        .map(|i| {
            // A cada 4: um esperando, dois trabalhando, um que terminou (idle; o aviso vem do observador).
            let status = match i % 4 {
                0 => "waiting",
                1 | 2 => "busy",
                _ => "idle",
            };
            let base = now - 60_000 * (i as u64 + 1);
            Agent {
                id: format!("fake:{i}"),
                cli: if i % 5 == 4 { "codex" } else { "claude" },
                session: format!("fake-{i}"),
                pid: 0,
                name: format!("{} {}", NAMES[i % 6], if i >= 6 { (i / 6 + 1).to_string() } else { String::new() }).trim().to_string(),
                project: PROJECTS[i % 6].into(),
                cwd: format!(r"C:\projetos\{}", PROJECTS[i % 6]),
                status,
                waiting_for: (status == "waiting").then(|| "permissão".to_string()),
                activity: (status != "idle").then(|| "Editando auth.ts".to_string()),
                recent: vec![
                    Activity { text: "Editando auth.ts".into(), at: base },
                    Activity { text: "Rodando os testes".into(), at: base - 40_000 },
                    Activity { text: "Lendo session.ts".into(), at: base - 95_000 },
                ],
                question: (status == "waiting").then(|| "Pede permissão para rodar: npm run migrate -- --env=staging".to_string()),
                since: base,
                hwnd: 0,
            }
        })
        .collect();
    (list, only)
}

// ---------- observador ----------

/// Atualiza a lista a cada segundo; avisa o launcher e a barra quando algo muda.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let mut scanner = Scanner::default();
        let mut prev: HashMap<String, (&'static str, u64)> = HashMap::new();
        let mut last_rows: Option<Vec<Row>> = None;
        loop {
            let st = app.state::<AppState>();
            let list = scanner.scan();
            let fg = win::foreground_window() as i64;
            let now = now_ms();
            {
                let mut notices = st.agent_notices.lock().unwrap();
                for a in &list {
                    match prev.get(&a.id) {
                        // Terminou um turno de verdade enquanto você não olhava o terminal dele.
                        Some(&("busy", since)) if a.status == "idle" && now.saturating_sub(since) >= MIN_BUSY_MS => {
                            // Olhando pro terminal dele agora? Só não avisa se a janela for só dele
                            // (várias abas de agentes na mesma janela: você pode estar em outra).
                            let shared = list.iter().filter(|b| b.hwnd == a.hwnd).count() > 1;
                            if a.hwnd == 0 || a.hwnd != fg || shared {
                                notices.insert(a.id.clone(), now);
                            }
                        }
                        _ => {}
                    }
                    if a.status != "idle" {
                        notices.remove(&a.id); // voltou a trabalhar: o aviso antigo não vale mais
                    }
                    #[cfg(debug_assertions)]
                    if a.id.starts_with("fake:") && a.status == "idle" && !prev.contains_key(&a.id) {
                        notices.insert(a.id.clone(), now); // agentes de teste "terminados"
                    }
                }
                let alive: HashSet<&str> = list.iter().map(|a| a.id.as_str()).collect();
                notices.retain(|id, at| alive.contains(id.as_str()) && now.saturating_sub(*at) < NOTICE_TTL_MS);
                // Escondido "até mudar": mudou o status (since), volta a aparecer.
                st.agent_muted.lock().unwrap().retain(|id, since| list.iter().any(|a| &a.id == id && a.since == *since));
                prev = list.iter().map(|a| (a.id.clone(), (a.status, a.since))).collect();
            }

            let changed = *st.agents.read().unwrap() != list;
            if changed {
                *st.agents.write().unwrap() = list;
                let _ = app.emit_to("main", "agents", ());
            }
            let rows = rows(&app);
            if last_rows.as_ref() != Some(&rows) {
                crate::agent_chips::update(&app, &rows);
                last_rows = Some(rows);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// O que a barra mostra: quem está trabalhando, esperando ou acabou de terminar.
pub fn rows(app: &AppHandle) -> Vec<Row> {
    let st = app.state::<AppState>();
    let notices = st.agent_notices.lock().unwrap();
    let muted = st.agent_muted.lock().unwrap();
    let rows = st
        .agents
        .read()
        .unwrap()
        .iter()
        .filter_map(|a| {
            let notice = notices.contains_key(&a.id).then_some("done");
            let hidden = muted.get(&a.id) == Some(&a.since);
            (!hidden && (a.status != "idle" || notice.is_some())).then(|| Row { agent: a.clone(), notice })
        })
        .collect();
    rows
}

/// Tira da barra: o aviso de "terminou" some; quem está trabalhando ou esperando fica
/// escondido até o status mudar.
pub fn dismiss(app: &AppHandle, id: &str) {
    let st = app.state::<AppState>();
    if st.agent_notices.lock().unwrap().remove(id).is_none() {
        if let Some(a) = st.agents.read().unwrap().iter().find(|a| a.id == id) {
            st.agent_muted.lock().unwrap().insert(id.to_string(), a.since);
        }
    }
    let rows = rows(app);
    crate::agent_chips::update(app, &rows);
}

/// Vai para o terminal do agente (e dá o aviso dele por visto).
pub fn focus(app: &AppHandle, id: &str) -> Result<(), String> {
    let hwnd = {
        let st = app.state::<AppState>();
        let agents = st.agents.read().unwrap();
        agents.iter().find(|a| a.id == id).map(|a| a.hwnd).ok_or("Esse agente já foi fechado")?
    };
    dismiss(app, id);
    if hwnd == 0 {
        return Err("Não achei a janela do terminal desse agente".into());
    }
    win::focus_window(hwnd)
}

// ---------- itens do launcher ----------

fn ago_ms(ms: u64) -> String {
    let s = now_ms().saturating_sub(ms) / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => format!("{} dias", s / 86400),
    }
}

fn item(a: &Agent, notice: bool, score: i64) -> Item {
    let (glyph, state) = match (a.status, notice) {
        ("waiting", _) => ("!", format!("Esperando você{}", a.waiting_for.as_deref().map(|w| format!(" ({w})")).unwrap_or_default())),
        ("busy", _) => ("●", format!("Trabalhando há {}", ago_ms(a.since))),
        (_, true) => ("✓", format!("Terminou há {}", ago_ms(a.since))),
        _ => ("○", format!("Parado há {}", ago_ms(a.since))),
    };
    let tone = if notice && a.status == "idle" { "done" } else { a.status };
    let mut parts = vec![state];
    if let Some(act) = &a.activity {
        parts.push(act.clone());
    }
    parts.push(a.project.clone());
    let cli = if a.cli == "claude" { "Claude Code" } else { "Codex" };
    Item::new("agent", format!("agent:{}", a.id), &a.name, Action::Agent(a.id.clone()))
        .sub(parts.join(" · "))
        .glyph(glyph)
        .tone(tone)
        .score(score)
        .meta(json!({ "cwd": a.cwd, "session": a.session, "pid": a.pid, "cli": a.cli, "cliLabel": cli }))
}

/// Modo "agentes": todos, ou filtrados pelo nome/projeto.
pub fn list(app: &AppHandle, qf: &str) -> Vec<Item> {
    let st = app.state::<AppState>();
    let notices = st.agent_notices.lock().unwrap();
    let items: Vec<Item> = st
        .agents
        .read()
        .unwrap()
        .iter()
        .filter(|a| qf.is_empty() || fold(&a.name).contains(qf) || fold(&a.project).contains(qf))
        .map(|a| item(a, notices.contains_key(&a.id), 0))
        .collect();
    if items.is_empty() {
        let msg = if qf.is_empty() { "Nenhum agente aberto" } else { "Nenhum agente com esse nome" };
        return vec![Item::new("agent", "agent:none", msg, Action::Fill("agentes ".into()))
            .sub("Sessões abertas do Claude Code e do Codex aparecem aqui")
            .glyph("○")];
    }
    items
}

/// Busca normal: agentes pelo nome da sessão ou do projeto, e o atalho pro modo "agentes".
pub fn search(app: &AppHandle, qf: &str, m: &SkimMatcherV2) -> Vec<Item> {
    let st = app.state::<AppState>();
    let notices = st.agent_notices.lock().unwrap();
    let mut out: Vec<Item> = st
        .agents
        .read()
        .unwrap()
        .iter()
        .filter_map(|a| {
            let s = fuzzy(m, &fold(&a.name), qf).max(fuzzy(m, &fold(&a.project), qf))?;
            Some(item(a, notices.contains_key(&a.id), s - 50))
        })
        .collect();
    if "agentes".starts_with(qf) || "agents".starts_with(qf) || fold("agentes de ia").contains(qf) {
        let n = st.agents.read().unwrap().len();
        let busy = st.agents.read().unwrap().iter().filter(|a| a.status != "idle").count();
        out.push(
            Item::new("agent", "agents:all", "Agentes de IA", Action::Fill("agentes ".into()))
                .sub(format!("{n} abertos · {busy} ativos · digite \"agentes\""))
                .glyph("◎")
                .score(160 + qf.len() as i64 * 10),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn labels() {
        assert_eq!(super::tool_label("Edit", &json!({"file_path": "C:\\x\\main.rs"})), "Editando main.rs");
        assert_eq!(super::tool_label("Bash", &json!({"command": "cargo test", "description": "Rodar testes"})), "Rodar testes");
        assert_eq!(super::tool_label("shell", &json!({"command": ["cargo", "build"]})), "Rodando cargo build");
        assert_eq!(super::tool_label("mcp__github__create_pr", &json!({})), "Usando create_pr");
    }
}

