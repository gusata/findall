//! Tipo comum de resultado: todo provedor (apps, arquivos, calculadora...) devolve `Item`s.

use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Action {
    /// Caminho, atalho ou URL aberto pelo shell.
    Open(String),
    /// App registrado no shell (shell:AppsFolder\<id>).
    Shell(String),
    Copy(String),
    /// Copia e cola na janela que estava em foco antes.
    Paste(String),
    /// Comando de terminal (PowerShell).
    Run(String),
    System(String),
    Kill(String),
    /// Traz uma janela aberta para a frente (HWND).
    Window(i64),
    /// Pergunta para a IA (tratado no front).
    Ai(String),
    /// Substitui o texto da busca (tratado no front).
    Fill(String),
    /// Texto de snippet, com as variáveis expandidas só na hora de colar.
    Snippet(String),
    /// Organiza uma janela (hwnd 0 = a que estava em foco antes de abrir o launcher).
    Arrange { hwnd: i64, how: String },
    CloseWindow(i64),
    OpenWith(String),
    Properties(String),
    Trash(String),
    /// Abre um terminal na pasta (ou na pasta do arquivo).
    TerminalAt(String),
    Rename { path: String, name: String },
    /// Vai para o terminal de um agente de IA (id do agente).
    Agent(String),
    /// Encerra um processo (e os filhos) pelo PID.
    KillPid(u32),
    /// Começa um timer (com chip e contagem) ou um lembrete (só a notificação).
    Timer { ms: u64, label: String, reminder: bool },
    TimerCancel(String),
}

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub subtitle: String,
    /// Chave para o comando `icon` (file:<caminho> ou shell:<appid>).
    pub icon: Option<String>,
    /// Símbolo usado quando não há ícone.
    pub glyph: Option<String>,
    pub action: Action,
    /// Pede um segundo Enter antes de executar.
    pub confirm: bool,
    /// Fixado pelo usuário (sempre no topo quando aparece).
    pub pinned: bool,
    /// Cor do ícone (ex.: status de um agente: busy, waiting, idle).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<&'static str>,
    /// Dados extras para o menu de ações.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<serde_json::Value>,
    #[serde(skip)]
    pub score: i64,
}

impl Item {
    pub fn new(kind: &'static str, id: impl Into<String>, title: impl Into<String>, action: Action) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            subtitle: String::new(),
            icon: None,
            glyph: None,
            action,
            confirm: false,
            pinned: false,
            tone: None,
            meta: None,
            score: 0,
        }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Self {
        self.subtitle = s.into();
        self
    }
    pub fn icon(mut self, key: impl Into<String>) -> Self {
        self.icon = Some(key.into());
        self
    }
    pub fn glyph(mut self, g: &str) -> Self {
        self.glyph = Some(g.into());
        self
    }
    pub fn tone(mut self, t: &'static str) -> Self {
        self.tone = Some(t);
        self
    }
    pub fn meta(mut self, m: serde_json::Value) -> Self {
        self.meta = Some(m);
        self
    }
    pub fn confirm(mut self) -> Self {
        self.confirm = true;
        self
    }
    pub fn score(mut self, s: i64) -> Self {
        self.score = s;
        self
    }
}

pub fn matcher() -> SkimMatcherV2 {
    SkimMatcherV2::default().ignore_case()
}

/// Busca aproximada com bônus para prefixo do nome ou de uma palavra.
/// `lower` e `ql` já passados por `util::fold` (minúsculas, sem acento).
pub fn fuzzy(m: &SkimMatcherV2, lower: &str, ql: &str) -> Option<i64> {
    let mut s = m.fuzzy_match(lower, ql)?;
    if lower.starts_with(ql) {
        s += 200;
    } else if lower.split([' ', '-', '_', '.']).any(|w| w.starts_with(ql)) {
        s += 100;
    }
    Some(s)
}
