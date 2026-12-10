//! Comandos do sistema e do próprio launcher.

use fuzzy_matcher::skim::SkimMatcherV2;
use tauri::{AppHandle, Manager};

use crate::item::{fuzzy, Action, Item};
use crate::state::AppState;
use crate::win;

struct Cmd {
    id: &'static str,
    title: &'static str,
    keywords: &'static str,
    glyph: &'static str,
    confirm: bool,
}

const fn cmd(id: &'static str, title: &'static str, keywords: &'static str, glyph: &'static str, confirm: bool) -> Cmd {
    Cmd { id, title, keywords, glyph, confirm }
}

const CMDS: &[Cmd] = &[
    cmd("lock", "Bloquear computador", "lock bloquear travar", "🔒", false),
    cmd("sleep", "Suspender", "sleep suspender dormir hibernar", "🌙", false),
    cmd("shutdown", "Desligar", "shutdown desligar", "⏻", true),
    cmd("restart", "Reiniciar", "restart reboot reiniciar", "↻", true),
    cmd("logout", "Sair da conta (logoff)", "logout logoff sair", "⇥", true),
    cmd("emptybin", "Esvaziar lixeira", "lixeira trash recycle bin esvaziar", "🗑", true),
    cmd("darkmode", "Alternar modo escuro", "dark mode escuro claro tema theme", "◐", false),
    cmd("settings", "Configurações do Spotlight", "settings preferencias configuracoes spotlight", "⚙", false),
    cmd("reindex", "Reindexar apps e arquivos", "reindex reindexar atualizar indice", "⟳", false),
    cmd("plugins", "Abrir pasta de plugins", "plugins pasta extensoes", "🧩", false),
    cmd("quit", "Sair do Spotlight", "quit exit fechar spotlight", "✕", false),
];

pub fn search(ql: &str, m: &SkimMatcherV2) -> Vec<Item> {
    CMDS.iter()
        .filter_map(|c| {
            let by_name = fuzzy(m, &crate::util::fold(c.title), ql);
            let by_keyword = c
                .keywords
                .split(' ')
                .any(|k| k.starts_with(ql))
                .then_some(150 + ql.len() as i64 * 10);
            let score = by_name.max(by_keyword)?;
            let mut item = Item::new("cmd", format!("sys:{}", c.id), c.title, Action::System(c.id.into()))
                .sub("Comando")
                .glyph(c.glyph)
                .score(score - 20);
            if c.confirm {
                item = item.confirm();
            }
            Some(item)
        })
        .collect()
}

pub fn run(app: &AppHandle, id: &str) -> Result<(), String> {
    let spawn = |program: &str, args: &[&str]| {
        win::hidden(program).args(args).spawn().map(|_| ()).map_err(|e| e.to_string())
    };
    match id {
        "lock" => spawn("rundll32.exe", &["user32.dll,LockWorkStation"]),
        "sleep" => win::suspend(),
        "shutdown" => spawn("shutdown", &["/s", "/t", "0"]),
        "restart" => spawn("shutdown", &["/r", "/t", "0"]),
        "logout" => spawn("shutdown", &["/l"]),
        "emptybin" => win::empty_recycle_bin(),
        "darkmode" => win::toggle_dark_mode(),
        "settings" => {
            crate::open_settings(app);
            Ok(())
        }
        "reindex" => {
            crate::icons::clear(app);
            crate::refresh(app, true);
            Ok(())
        }
        "plugins" => {
            let dir = app.state::<AppState>().plugins_dir();
            let _ = std::fs::create_dir_all(&dir);
            win::shell_execute(&dir.to_string_lossy(), None)
        }
        "quit" => {
            app.exit(0);
            Ok(())
        }
        _ => Err(format!("comando desconhecido: {id}")),
    }
}
