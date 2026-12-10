//! Música tocando agora: lê a sessão de mídia do Windows (a mesma do painel de mídia do Win11),
//! então funciona com Spotify, navegadores, Media Player e qualquer app que se registre nela.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::Serialize;
use windows::core::Interface;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
    GlobalSystemMediaTransportControlsSessionPlaybackControls as Controls,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use tauri::{AppHandle, Manager as _};
use windows_future::IAsyncOperation;

use crate::apps::Kind;
use crate::state::AppState;
use crate::win;

#[derive(Serialize)]
pub struct Media {
    title: String,
    artist: String,
    app: String,
    playing: bool,
    can_prev: bool,
    can_next: bool,
    /// Em ms; `None` quando o app não informa (vários sites no navegador).
    position: Option<u64>,
    duration: Option<u64>,
    /// Capa como data URL.
    art: Option<String>,
}

fn manager() -> Option<Manager> {
    static M: OnceLock<Mutex<Option<Manager>>> = OnceLock::new();
    let cell = M.get_or_init(Default::default);
    let mut m = cell.lock().unwrap();
    if m.is_none() {
        unsafe {
            // Se a thread já estiver em STA, segue nela: os objetos de mídia são agile.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        *m = Manager::RequestAsync().and_then(|op| op.join()).ok();
    }
    m.clone()
}

/// A sessão que o Windows considera atual; se ela estiver pausada e outra tocando, a que toca.
fn session() -> Option<Session> {
    let mgr = manager()?;
    let current = mgr.GetCurrentSession().ok();
    if current.as_ref().is_some_and(is_playing) {
        return current;
    }
    let playing = mgr.GetSessions().ok().and_then(|list| {
        (0..list.Size().unwrap_or(0)).filter_map(|i| list.GetAt(i).ok()).find(is_playing)
    });
    playing.or(current)
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing)
}

/// Nome amigável do app a partir do id da sessão ("Spotify.exe",
/// "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", ou só o hash de um navegador
/// Chromium, que vale pra Chrome, Vivaldi… e se resolve pelo que está aberto).
fn app_name(app: &AppHandle, id: &str) -> String {
    static CACHE: Mutex<Option<(String, String)>> = Mutex::new(None);
    if let Some((k, v)) = CACHE.lock().unwrap().as_ref() {
        if k == id {
            return v.clone();
        }
    }
    let name = from_index(app, id).unwrap_or_else(|| guess(id));
    *CACHE.lock().unwrap() = Some((id.to_string(), name.clone()));
    name
}

/// Procura nos apps do shell (o id deles é o AppUserModelID).
fn from_index(app: &AppHandle, id: &str) -> Option<String> {
    let st = app.state::<AppState>();
    let apps = st.apps.read().unwrap();
    let lower = id.to_lowercase();
    let matches: Vec<_> = apps
        .iter()
        .filter(|e| e.kind == Kind::Shell)
        .filter(|e| {
            let t = e.target.to_lowercase();
            t == lower || t.ends_with(&format!(".{lower}")) || t.ends_with(&format!("!{lower}"))
        })
        .collect();
    match matches.len() {
        0 => None,
        1 => Some(matches[0].name.clone()),
        _ => {
            // Mesmo hash em vários navegadores: fica com o que está rodando.
            let running: Vec<String> = win::processes().iter().map(|p| p.to_lowercase()).collect();
            let first = |t: &str| t.split(['.', '!', '_']).next().unwrap_or("").to_lowercase();
            matches
                .iter()
                .find(|e| running.contains(&format!("{}.exe", first(&e.target))))
                .or(matches.first())
                .map(|e| e.name.clone())
        }
    }
}

fn guess(id: &str) -> String {
    let lower = id.to_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("zunemusic", "Media Player"),
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("308046b0af4a39cb", "Firefox"),
        ("vlc", "VLC"),
    ];
    if let Some((_, name)) = known.iter().find(|(k, _)| lower.contains(k)) {
        return name.to_string();
    }
    let base = id.split('!').next().unwrap_or(id);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.trim_end_matches(".exe").trim_end_matches(".EXE");
    let base = base.rsplit('.').next().unwrap_or(base);
    // Hash sem significado: melhor não mostrar nada.
    if base.len() >= 16 && base.chars().all(|c| c.is_ascii_alphanumeric()) && base.chars().any(|c| c.is_ascii_digit()) {
        return String::new();
    }
    base.to_string()
}

/// Lê a capa uma vez por faixa (a leitura do stream é o que custa).
fn art(key: &str, props: &Props) -> Option<String> {
    static CACHE: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);
    if let Some((k, v)) = CACHE.lock().unwrap().as_ref() {
        if k == key {
            return v.clone();
        }
    }
    let read = || -> windows::core::Result<String> {
        let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
        let size = stream.Size()? as u32;
        if size == 0 || size > 8 * 1024 * 1024 {
            return Err(windows::core::Error::empty());
        }
        let mime = stream.ContentType().map(|m| m.to_string()).unwrap_or_default();
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size)?.cast::<IAsyncOperation<u32>>()?.join()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        let mime = if mime.starts_with("image/") { mime } else { "image/png".into() };
        Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&buf)))
    };
    let v = read().ok();
    *CACHE.lock().unwrap() = Some((key.to_string(), v.clone()));
    v
}

/// Agora, em ticks de 100 ns desde 1601 (o `DateTime` do WinRT).
fn now_ticks() -> i64 {
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (unix.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

pub fn state(app: &AppHandle) -> Option<Media> {
    let s = session()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
    let app = app_name(app, &s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default());

    let info = s.GetPlaybackInfo().ok()?;
    let playing = info.PlaybackStatus().is_ok_and(|st| st == Status::Playing);
    let controls = info.Controls().ok();
    let can = |f: fn(&Controls) -> windows::core::Result<bool>| {
        controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
    };

    let (mut position, mut duration) = (None, None);
    if let Ok(t) = s.GetTimelineProperties() {
        let start = t.StartTime().map(|x| x.Duration).unwrap_or(0);
        let end = t.EndTime().map(|x| x.Duration).unwrap_or(0);
        if end > start {
            let mut pos = t.Position().map(|x| x.Duration).unwrap_or(0) - start;
            // A posição é de quando o app atualizou por último; tocando, soma o tempo desde então.
            if playing {
                if let Ok(at) = t.LastUpdatedTime() {
                    if at.UniversalTime > 0 {
                        pos += (now_ticks() - at.UniversalTime).max(0);
                    }
                }
            }
            let len = end - start;
            position = Some((pos.clamp(0, len) / 10_000) as u64);
            duration = Some((len / 10_000) as u64);
        }
    }

    let key = format!("{app}\u{1}{title}\u{1}{artist}");
    Some(Media {
        art: art(&key, &props),
        title,
        artist,
        app,
        playing,
        can_prev: can(|c| c.IsPreviousEnabled()),
        can_next: can(|c| c.IsNextEnabled()),
        position,
        duration,
    })
}

pub fn control(action: &str) -> Result<(), String> {
    let s = session().ok_or("Nada tocando")?;
    let op = match action {
        "toggle" => s.TryTogglePlayPauseAsync(),
        "next" => s.TrySkipNextAsync(),
        "prev" => s.TrySkipPreviousAsync(),
        _ => return Err(format!("Ação de mídia desconhecida: {action}")),
    };
    op.and_then(|o| o.join()).map(|_| ()).map_err(|e| e.message().to_string())
}

