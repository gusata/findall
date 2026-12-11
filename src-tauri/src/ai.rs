//! IA sem login próprio: roda a CLI que o usuário já tem (Claude Code ou Codex),
//! então a pergunta sai pela assinatura dele. O prompt vai pelo stdin (sem problemas de aspas).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, RwLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::item::{Action, Item};
use crate::settings::Settings;
use crate::state::AppState;
use crate::win;

const SYSTEM: &str = "Voce esta respondendo dentro do FindAll, um launcher para Windows. \
Seja direto e conciso. Use markdown simples. Responda no idioma da pergunta.";

#[derive(Clone, Serialize)]
pub struct Cli {
    pub name: String,
    pub label: String,
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Default)]
pub struct AiState {
    pub clis: RwLock<Vec<Cli>>,
    running: Mutex<Option<u32>>,
    /// Id da pergunta atual; respostas de perguntas antigas são descartadas.
    current: AtomicU32,
}

#[derive(Clone, Serialize)]
struct Chunk {
    id: u32,
    text: String,
}

#[derive(Clone, Serialize)]
struct Done {
    id: u32,
    text: Option<String>,
    error: Option<String>,
    /// Sessão da CLI, para continuar a conversa.
    session: Option<String>,
}

fn find(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var("PATH")
        .unwrap_or_default()
        .split(';')
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    // Locais padrão, caso o app tenha sido iniciado com um PATH reduzido.
    if let Ok(home) = std::env::var("USERPROFILE") {
        dirs.push(Path::new(&home).join(r".local\bin"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(Path::new(&appdata).join("npm"));
    }
    dirs.iter()
        .flat_map(|d| ["exe", "cmd", "bat"].map(|ext| d.join(format!("{name}.{ext}"))))
        .find(|p| p.is_file())
}

pub fn detect() -> Vec<Cli> {
    [("claude", "Claude"), ("codex", "Codex")]
        .into_iter()
        .filter_map(|(name, label)| Some(Cli { name: name.into(), label: label.into(), path: find(name)? }))
        .collect()
}

impl AiState {
    pub fn pick(&self, pref: &str) -> Option<Cli> {
        let clis = self.clis.read().unwrap();
        clis.iter().find(|c| c.name == pref).or_else(|| clis.first()).cloned()
    }

    pub fn cancel(&self) {
        self.current.fetch_add(1, Ordering::SeqCst);
        if let Some(pid) = self.running.lock().unwrap().take() {
            win::kill_tree(pid);
        }
    }
}

pub fn items(ai: &AiState, s: &Settings, prompt: &str) -> Vec<Item> {
    match ai.pick(&s.ai) {
        None => vec![Item::new("ai", "ai:none", "Nenhuma CLI de IA encontrada", Action::Fill("?".into()))
            .sub("Instale e faça login no Claude Code (claude) ou no Codex (codex)")
            .glyph("✦")],
        Some(cli) => {
            let title = if prompt.is_empty() { format!("Pergunte ao {}…", cli.label) } else { prompt.to_string() };
            vec![Item::new("ai", "ai", title, Action::Ai(prompt.into()))
                .sub(format!("{} · usa a sua assinatura", cli.label))
                .glyph("✦")]
        }
    }
}

fn quote(a: &str) -> String {
    if a.is_empty() || a.contains([' ', '\t']) {
        format!("\"{a}\"")
    } else {
        a.to_string()
    }
}

/// .cmd/.bat (instalação via npm) precisam passar pelo cmd.exe.
fn command(path: &Path, args: &[String]) -> std::process::Command {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ext == "cmd" || ext == "bat" {
        let line = std::iter::once(quote(&path.to_string_lossy()))
            .chain(args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ");
        let mut c = win::hidden("cmd");
        std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/D /S /C \"{line}\""));
        c
    } else {
        let mut c = win::hidden(&path.to_string_lossy());
        c.args(args);
        c
    }
}

/// Começa a responder `prompt` com id `id` (gerado pelo front). Emite `ai-chunk` e `ai-done`.
/// Com `session`, continua a conversa anterior (`--resume` / `exec resume`).
pub fn ask(app: &AppHandle, id: u32, prompt: String, session: Option<String>) -> Result<String, String> {
    let st = app.state::<AppState>();
    let pref = st.settings.read().unwrap().ai.clone();
    let cli = st.ai.pick(&pref).ok_or("Nenhuma CLI de IA encontrada")?;
    st.ai.cancel();
    st.ai.current.store(id, Ordering::SeqCst);

    let work = std::env::temp_dir().join("findall-ai");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let last_message = work.join(format!("codex-{id}.txt"));
    let is_claude = cli.name == "claude";

    let out_file = last_message.to_string_lossy().into_owned();
    let (args, input): (Vec<String>, String) = if is_claude {
        let mut args: Vec<String> = [
            "-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
            "--tools", "", "--append-system-prompt", SYSTEM,
            // Não carrega plugins, hooks e MCPs do usuário: de ~15s para ~2s por pergunta.
            // O login continua o mesmo (credenciais não fazem parte das settings).
            "--setting-sources", "project", "--strict-mcp-config",
        ]
        .map(String::from)
        .to_vec();
        if let Some(s) = &session {
            args.extend(["--resume".into(), s.clone()]);
        }
        (args, prompt)
    } else if let Some(s) = &session {
        // `exec resume` herda sandbox e pasta da sessão original; "-" = prompt pelo stdin.
        let args = [
            "exec", "resume", "--json", "--skip-git-repo-check", "--ignore-user-config", "-o", &out_file, s, "-",
        ];
        (args.map(String::from).to_vec(), prompt)
    } else {
        let work_dir = work.to_string_lossy().into_owned();
        let args = [
            // --ignore-user-config: sem hooks/MCPs do usuário (de ~10s para ~4s); o login continua.
            "exec", "--json", "--skip-git-repo-check", "--ignore-user-config", "--sandbox", "read-only",
            "-C", &work_dir, "-o", &out_file,
        ];
        (args.map(String::from).to_vec(), format!("{SYSTEM}\n\n{prompt}"))
    };

    let mut child = command(&cli.path, &args)
        .current_dir(&work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("não consegui rodar {}: {e}", cli.label))?;
    *st.ai.running.lock().unwrap() = Some(child.id());

    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut stderr = child.stderr.take().unwrap();
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let app = app.clone();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let live = || st.ai.current.load(Ordering::SeqCst) == id;
        let mut final_text: Option<String> = None;
        let mut error: Option<String> = None;
        let mut streamed = String::new();
        let mut session_out = session;

        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if !live() {
                break;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if !is_claude {
                // Codex (--json): thread.started traz o id; agent_message traz a resposta inteira.
                match v["type"].as_str() {
                    Some("thread.started") => session_out = v["thread_id"].as_str().map(str::to_string),
                    Some("item.completed") if v["item"]["type"] == "agent_message" => {
                        if let Some(t) = v["item"]["text"].as_str() {
                            let piece = if streamed.is_empty() { t.to_string() } else { format!("\n\n{t}") };
                            streamed.push_str(&piece);
                            let _ = app.emit("ai-chunk", Chunk { id, text: piece });
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(s) = v["session_id"].as_str() {
                session_out = Some(s.to_string());
            }
            match v["type"].as_str() {
                Some("stream_event") => {
                    let ev = &v["event"];
                    if ev["type"] == "content_block_delta" && ev["delta"]["type"] == "text_delta" {
                        if let Some(t) = ev["delta"]["text"].as_str() {
                            streamed.push_str(t);
                            let _ = app.emit("ai-chunk", Chunk { id, text: t.into() });
                        }
                    }
                }
                Some("result") => {
                    let text = v["result"].as_str().map(str::to_string);
                    if v["is_error"].as_bool() == Some(true) {
                        error = text.or(Some("erro na CLI".into()));
                    } else {
                        final_text = text;
                    }
                }
                _ => {}
            }
        }

        let status = child.wait();
        let stderr = err_reader.join().unwrap_or_default();
        if !live() {
            return;
        }
        if !is_claude {
            final_text = std::fs::read_to_string(&last_message)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!streamed.is_empty()).then(|| streamed.clone()));
            let _ = std::fs::remove_file(&last_message);
        }
        if final_text.is_none() && streamed.is_empty() && error.is_none() {
            let tail: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
            let tail = tail[tail.len().saturating_sub(4)..].join("\n");
            error = Some(match status {
                Ok(s) if s.success() => "A CLI não devolveu resposta".into(),
                _ if tail.is_empty() => "A CLI saiu com erro (você está logado nela?)".into(),
                _ => tail,
            });
        }
        *st.ai.running.lock().unwrap() = None;
        let _ = app.emit("ai-done", Done { id, text: final_text, error, session: session_out });
    });

    Ok(cli.label)
}
