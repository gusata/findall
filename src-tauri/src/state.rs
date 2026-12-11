use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64};
use std::sync::{Mutex, RwLock};
use std::time::Instant;

use crate::agents::Agent;
use crate::ai::AiState;
use crate::apps::Entry;
use crate::clipboard::Clip;
use crate::convert::Rates;
use crate::files::FileEntry;
use crate::plugins::Plugin;
use crate::recent::Recent;
use crate::settings::Settings;
use crate::usage::Usage;

#[derive(Default)]
pub struct Refreshed {
    pub apps: Option<Instant>,
    pub files: Option<Instant>,
    pub rates: Option<Instant>,
    pub recent: Option<Instant>,
}

pub struct AppState {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub settings: RwLock<Settings>,
    pub apps: RwLock<Vec<Entry>>,
    pub files: RwLock<Vec<FileEntry>>,
    pub usage: Mutex<Usage>,
    pub clipboard: Mutex<VecDeque<Clip>>,
    pub plugins: RwLock<Vec<Plugin>>,
    pub rates: RwLock<Option<Rates>>,
    pub icons: Mutex<HashMap<String, Option<String>>>,
    /// Ids dos atalhos globais (principal, clipboard, IA com seleção).
    pub hotkeys: Mutex<(u32, u32, u32)>,
    pub refreshed: Mutex<Refreshed>,
    pub ai: AiState,
    pub recent: RwLock<Vec<Recent>>,
    pub watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// Último "estou vivo" que a página respondeu (ver `show`).
    pub ack: AtomicU64,
    pub shown: AtomicU64,
    /// Launcher aberto (a janela nunca é escondida de verdade, só "cloaked").
    pub open: AtomicBool,
    /// Janela que tinha o foco antes de abrir, pra devolver ao fechar.
    pub previous_focus: AtomicIsize,
    /// Captura de seleção em andamento: o histórico do clipboard não registra nada.
    pub clip_pause: AtomicBool,
    /// Número de sequência do clipboard que o histórico deve ignorar (a restauração).
    pub clip_ignore: AtomicU32,
    /// Agentes de IA abertos (Claude Code, Codex), atualizados a cada segundo.
    pub agents: RwLock<Vec<Agent>>,
    /// Agentes que terminaram e você ainda não viu → quando terminaram (ms).
    pub agent_notices: Mutex<HashMap<String, u64>>,
    /// Agentes que você tirou da barra → status (since) em que estavam.
    pub agent_muted: Mutex<HashMap<String, u64>>,
}

impl AppState {
    pub fn new(config_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            settings: RwLock::new(Settings::load(&config_dir.join("settings.json"))),
            usage: Mutex::new(Usage::load(config_dir.join("usage.json"))),
            rates: RwLock::new(Rates::load(&cache_dir.join("rates.json"))),
            apps: Default::default(),
            files: Default::default(),
            clipboard: Default::default(),
            plugins: Default::default(),
            icons: Default::default(),
            hotkeys: Default::default(),
            refreshed: Default::default(),
            ai: Default::default(),
            recent: Default::default(),
            watcher: Default::default(),
            ack: Default::default(),
            shown: Default::default(),
            open: Default::default(),
            previous_focus: Default::default(),
            clip_pause: Default::default(),
            clip_ignore: Default::default(),
            agents: Default::default(),
            agent_notices: Default::default(),
            agent_muted: Default::default(),
            config_dir,
            cache_dir,
        }
    }

    pub fn settings_path(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.config_dir.join("plugins")
    }

    pub fn rates_path(&self) -> PathBuf {
        self.cache_dir.join("rates.json")
    }
}
