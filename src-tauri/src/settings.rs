use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct WebShortcut {
    pub key: String,
    pub name: String,
    /// URL com `{q}` no lugar da busca.
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    pub clipboard_hotkey: String,
    /// Copia o texto selecionado e abre as ações de IA para ele.
    pub ai_hotkey: String,
    /// acrylic | mica | none
    pub effect: String,
    pub autostart: bool,
    pub clipboard_history: bool,
    pub folders: Vec<String>,
    pub currency: String,
    /// auto | claude | codex
    pub ai: String,
    pub web: Vec<WebShortcut>,
    /// Mostra "Buscar na web" no fim dos resultados.
    pub web_fallback: bool,
    pub snippets: Vec<Snippet>,
    /// Mostra a mini-barra de agentes de IA no canto da tela.
    pub agents_bar: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Snippet {
    /// Palavra-chave (ex.: "email"). Digite ";email" ou só "email".
    pub key: String,
    pub name: String,
    /// Aceita {date}, {time}, {datetime}, {weekday}, {clipboard}, {cursor} e {input:Rótulo}.
    pub text: String,
}

impl Default for Settings {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let web = |key: &str, name: &str, url: &str| WebShortcut { key: key.into(), name: name.into(), url: url.into() };
        Self {
            hotkey: "alt+space".into(),
            clipboard_hotkey: "alt+shift+v".into(),
            ai_hotkey: "alt+shift+space".into(),
            effect: "acrylic".into(),
            autostart: true,
            clipboard_history: true,
            folders: ["Desktop", "Documents", "Downloads"]
                .iter()
                .map(|f| format!(r"{home}\{f}"))
                .collect(),
            currency: "BRL".into(),
            ai: "auto".into(),
            web_fallback: true,
            agents_bar: true,
            snippets: vec![Snippet {
                key: "data".into(),
                name: "Data de hoje".into(),
                text: "{date}".into(),
            }],
            web: vec![
                web("g", "Google", "https://www.google.com/search?q={q}"),
                web("yt", "YouTube", "https://www.youtube.com/results?search_query={q}"),
                web("gh", "GitHub", "https://github.com/search?q={q}"),
                web("w", "Wikipedia", "https://pt.wikipedia.org/w/index.php?search={q}"),
                web("maps", "Google Maps", "https://www.google.com/maps/search/{q}"),
                web("tr", "Google Tradutor", "https://translate.google.com/?sl=auto&tl=pt&text={q}"),
            ],
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap())
    }
}
