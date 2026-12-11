<div align="center">

# FindAll

**A fast, keyboard-first launcher for Windows 11.**

Press <kbd>Alt</kbd>+<kbd>Space</kbd>, type, hit <kbd>Enter</kbd>.<br>
Apps, files, math, conversions, clipboard history, snippets, window layouts, AI, your coding agents and timers, in one search bar.

[**Download the latest release**](../../releases/latest)

</div>

---

## Contents

- [Install](#install)
- [Quick start](#quick-start)
- [Features](#features)
  - [Search](#search)
  - [Calculator and conversions](#calculator-and-conversions)
  - [Clipboard history](#clipboard-history)
  - [Snippets](#snippets)
  - [Action menu](#action-menu)
  - [AI](#ai)
  - [AI on selected text](#ai-on-selected-text)
  - [AI coding agents](#ai-coding-agents)
  - [Timers and reminders](#timers-and-reminders)
  - [Window layouts](#window-layouts)
  - [Now playing](#now-playing)
  - [System commands](#system-commands)
  - [Web search](#web-search)
  - [Plugins](#plugins)
- [Keyboard reference](#keyboard-reference)
- [Settings](#settings)
- [Privacy](#privacy)
- [Building from source](#building-from-source)
- [Releasing](#releasing)
- [Project structure](#project-structure)

---

## Install

1. Download `FindAll_x.y.z_x64-setup.exe` from the [releases page](../../releases/latest).
2. Run it. It installs for your user only, so no administrator rights are needed.
3. FindAll starts in the system tray. Press <kbd>Alt</kbd>+<kbd>Space</kbd>.

> [!NOTE]
> The installer is not code-signed yet, so Windows SmartScreen may say *"Windows protected your PC"*. Click **More info → Run anyway**.

**Requirements:** Windows 10 or 11 (64-bit) with the Microsoft Edge WebView2 runtime. Windows 11 already includes it, and the installer downloads it if it's missing.

> [!IMPORTANT]
> The interface and command keywords are in **Brazilian Portuguese** (for example `timer`, `lembrar`, `janela`, `agentes`). The keywords are listed below.

## Quick start

| Type | Get |
|---|---|
| `code` | Open Visual Studio Code |
| `relatório` | Find files and folders |
| `12*(3+4)` | `84`, press Enter to copy |
| `10 km em mi` | `6.2137 mi` |
| `100 usd em brl` | Live currency conversion |
| `cb` | Clipboard history |
| `;email` | Paste a snippet |
| `? how do I undo a git commit` | Ask the AI |
| `> ipconfig` | Run in PowerShell |
| `timer 25m focus` | Countdown timer with a notification |
| `lembrar 15:00 standup` | Reminder at 15:00 |
| `janela esquerda` | Snap the current window to the left half |
| `agentes` | Your running Claude Code / Codex sessions |
| `g cats` | Search Google |

## Features

### Search

One list, ranked by what you use most:

- **Apps** from the Start menu, the desktop and Microsoft Store (shell apps).
- **Files and folders.** FindAll uses [Everything](https://www.voidtools.com/) (`es.exe`) when it is installed, otherwise its own index of the folders you choose. The index updates live as files change.
- **Recent files** from Windows' *Recent* list, which works even with no index.
- **Open windows.** Type an app's name to switch to its window.
- **Pinned items** always stay on top when they match.

| Key | Action |
|---|---|
| <kbd>Enter</kbd> | Open |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Show in folder |
| <kbd>Shift</kbd>+<kbd>Enter</kbd> | Run as administrator |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> or <kbd>→</kbd> | [Action menu](#action-menu) |

### Calculator and conversions

- **Math:** `+ - * / % ^`, parentheses, comma or dot decimals, and `x`, `×` and `÷` also work.
- **Units:** length, mass, volume, data, time, speed, area and temperature, as in `5 kg em lb`, `30 c em f` and `2 gb em mb`. The separators `em`, `in`, `to`, `para` and `->` all work.
- **Currencies:** `100 usd em brl`, or just `100 usd` to convert to your default currency. Rates come from [open.er-api.com](https://open.er-api.com) and are cached.

Press <kbd>Enter</kbd> to copy the result.

### Clipboard history

Type `cb` or press <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> to see what you copied. Then:

- <kbd>Enter</kbd> pastes the entry into the window you were in.
- <kbd>Shift</kbd>+<kbd>Enter</kbd> only copies it.

The history is kept **in memory only**. Anything a password manager marks as private (KeePass, Bitwarden, 1Password…) is never recorded, the same rule Windows' own <kbd>Win</kbd>+<kbd>V</kbd> follows.

### Snippets

Type `;` and a snippet's name to paste it. You create snippets in Settings, and they support variables:

| Variable | Becomes |
|---|---|
| `{date}` · `{time}` · `{datetime}` · `{weekday}` | Current date and time |
| `{clipboard}` | What's on the clipboard |
| `{cursor}` | Where the caret lands after pasting |
| `{input:Name}` | Asks you for a value before pasting (asked once, even if repeated) |

### Action menu

Press <kbd>Ctrl</kbd>+<kbd>K</kbd> (or <kbd>→</kbd> at the end of the text) on any result to see everything you can do with it:

- **Files and folders:** show in folder, open with…, open a terminal here, copy path or name, ask the AI about the file, rename inline, move to the Recycle Bin, properties.
- **Apps and commands:** pin to the top or unpin, run as administrator.
- **Windows:** switch to, close, arrange.
- **AI agents:** go to the terminal, open the project folder, copy the resume command, kill.

### AI

Start a query with `?` to ask a question. The answer streams into the launcher, and you can keep the conversation going.

- <kbd>Enter</kbd> copies the answer.
- <kbd>Ctrl</kbd>+<kbd>Enter</kbd> pastes it.

FindAll talks to the AI through the CLIs you already have installed and signed in: [Claude Code](https://claude.com/claude-code) (`claude`) or [Codex](https://github.com/openai/codex) (`codex`). **There is no login and no API key inside FindAll.** Choose the CLI in Settings, or leave it on *Automatic*.

### AI on selected text

Select text in any app and press <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>. Pick what to do with it:

> Fix spelling and grammar · Improve the writing · Translate to English · Translate to Portuguese · More formal · More casual · Shorten · Summarize · Explain · Reply to this message · *or type your own instruction*

When the answer arrives:

- <kbd>Enter</kbd> **replaces the selection** in the original app.
- <kbd>Shift</kbd>+<kbd>Enter</kbd> only copies the answer.

Your clipboard is restored afterwards. FindAll copies the selection with <kbd>Ctrl</kbd>+<kbd>Insert</kbd> rather than <kbd>Ctrl</kbd>+<kbd>C</kbd>, so it never interrupts a running command in a terminal.

### AI coding agents

FindAll watches your **Claude Code** and **Codex** sessions and shows what they're doing.

**Agent chips.** While the launcher is open, small glass chips above the search bar show every agent that is working (blue pulse), waiting for you (orange **!**) or just finished (green).

- Click a chip, or press <kbd>Ctrl</kbd>+<kbd>↑</kbd>, to open its detail balloon. The balloon shows the status, the question or permission it's waiting on, and its last actions.
- Its menu lets you go to the terminal, open the project folder, copy the resume command or dismiss the chip.
- <kbd>←</kbd> <kbd>→</kbd> moves between chips, <kbd>Del</kbd> dismisses one and <kbd>Esc</kbd> goes back to the search.

**`agentes`** lists every open session, with the ones waiting for you first.

FindAll reads the session files the CLIs keep on disk (`~/.claude`, `~/.codex`). It doesn't change anything there.

### Timers and reminders

| Type | Get |
|---|---|
| `timer 25m focus` | 25-minute timer named "focus" (<kbd>Enter</kbd>), or a reminder at the end time (<kbd>Tab</kbd>) |
| `timer 1h30` · `timer 90s` · `timer 25` | Durations: `h`, `m`, `s`, combined, or a bare number of minutes |
| `lembrar 15:00 standup` · `lembrar às 9h30 call` | Reminder at a clock time |
| `lembrar 10m take out the cake` | Reminder after a delay |
| `timer` | Running timers (cancel them) and quick presets |

- **Chips:** running timers appear as chips next to the agents, with a live countdown. Their balloon has a progress bar and **Pause / Resume**, **+5 min** and **Cancel**.
- **When time is up:** a notification island slides down from the top of the screen with a sound, and offers **+5 min** and **OK**. After 6 seconds without interaction it shrinks into a small pill that stays until you dismiss it. Several notifications stack downward.
- **Restarts:** timers are saved to disk and survive restarts. Anything that expired while FindAll was closed notifies you when it starts again.

### Window layouts

Type `janela` (window) to arrange the window you were using before opening FindAll:

> left / right / top / bottom half · quarters · thirds · two-thirds · almost maximized · maximize · center · next monitor · minimize · restore

Typing a layout's name, for example "esquerda" or "maximizar", also works.

### Now playing

When something is playing (Spotify, a browser, Media Player, or any app that registers with Windows' media controls), a mini player slides out below the launcher. It shows the cover, title, artist and progress, with play/pause, previous and next buttons.

### System commands

Lock · Sleep · Shut down · Restart · Sign out · Empty Recycle Bin · Toggle dark mode · Reindex apps and files · Open plugins folder · Settings · Quit. Destructive commands ask you to press <kbd>Enter</kbd> twice.

### Web search

Type a shortcut, a space and your query: `g` Google · `yt` YouTube · `gh` GitHub · `w` Wikipedia · `maps` Google Maps · `tr` Google Translate. You can add your own shortcuts in Settings. Optionally, "Search the web" appears at the end of every result list.

### Plugins

A plugin is a folder in `%APPDATA%\com.findall.launcher\plugins\` with a `plugin.json`:

```json
{
  "name": "Generate UUID",
  "keyword": "uuid",
  "description": "Generates v4 UUIDs.",
  "command": "node",
  "args": ["main.js"]
}
```

When a query starts with the keyword (`uuid 3`), FindAll runs `command args… "<rest of the query>"` inside the plugin folder. The plugin answers with a JSON array on stdout:

```json
[{ "title": "main text", "subtitle": "optional", "glyph": "🧩", "action": { "type": "copy", "value": "…" } }]
```

| `action.type` | `value` | Does |
|---|---|---|
| `open` | path, shortcut or URL | Opens with the shell |
| `copy` | text | Copies |
| `paste` | text | Copies and pastes into the previous window |
| `run` | command | Runs in PowerShell |
| `fill` | text | Replaces the search text |
| `ai` | question | Asks the AI |

Plugins must answer within 5 seconds, and `command` must be on `PATH` (`node`, `python`, `powershell`…). Type `plugins` to open the folder, and run *Reindex apps and files* to reload plugins. An example plugin is created on first run.

## Keyboard reference

| Shortcut | Where | Does |
|---|---|---|
| <kbd>Alt</kbd>+<kbd>Space</kbd> | anywhere | Open / close FindAll |
| <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> | anywhere | Clipboard history |
| <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd> | anywhere | AI on the selected text |
| <kbd>↑</kbd> <kbd>↓</kbd> | launcher | Move through results |
| <kbd>Enter</kbd> | launcher | Run the selected result |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> / <kbd>Shift</kbd>+<kbd>Enter</kbd> | launcher | Secondary action (shown in the footer) |
| <kbd>Tab</kbd> | launcher | Autocomplete / alternative action |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | launcher | Action menu |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> | launcher | Focus the agent and timer chips |
| <kbd>Esc</kbd> | launcher | Back / close |

The global shortcuts can be changed in Settings, and the footer always shows the keys that work for the selected result.

## Settings

Right-click the tray icon → **Configurações…**, or type `configurações` in the launcher.

- **Shortcuts:** the launcher, clipboard and AI-on-selection hotkeys.
- **Appearance:** window background (Acrylic, Mica or Solid). Light and dark follow Windows.
- **System:** start with Windows, keep clipboard history, show AI agents above the launcher.
- **File search:** the folders to index.
- **Conversions and AI:** default currency, and which AI CLI to use (Automatic, Claude Code or Codex).
- **Web shortcuts:** add, edit or remove them, plus the "Search the web" fallback.
- **Snippets** and **plugins.**

Settings, snippets, pins, usage, timers and plugins are stored in `%APPDATA%\com.findall.launcher`.

## Privacy

FindAll runs entirely on your computer:

- **No account, no telemetry.**
- **Network:** the only built-in requests are currency rates. AI requests go through *your* `claude` / `codex` CLI.
- **Clipboard:** the history lives in memory only and skips password-manager content.
- **Agent sessions:** read-only.

## Building from source

You need [Rust](https://rustup.rs) (stable) and [Node.js](https://nodejs.org) 18+ on Windows.

```sh
npm install
npm run dev     # run with hot reload of the Rust side (UI files are served from disk)
npm run build   # installer → src-tauri/target/release/bundle/nsis/FindAll_<version>_x64-setup.exe
```

Run the unit tests (calculator, conversions, timers parsing…) with:

```sh
cd src-tauri
cargo test --no-default-features
```

## Releasing

Releases are built by GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)):

1. Bump `version` in `src-tauri/tauri.conf.json`.
2. Commit, then tag and push:
   ```sh
   git tag v0.2.0
   git push origin main v0.2.0
   ```
3. The workflow builds the installer on Windows and creates a **draft** release with it attached.
4. Review the draft on GitHub and click **Publish release**.

You can also start the workflow by hand from **Actions → Release → Run workflow**.

## Project structure

**Stack:** [Tauri 2](https://tauri.app) with a Rust backend, plain HTML/CSS/JS UI (no framework) and WebView2.

```
ui/                    Frontend: plain HTML, CSS and JS, one page per window
  index.html, main.js  The launcher (search, results, AI chat, action menu, chips logic)
  player.*             Now-playing mini player
  chip.*, balloon.*    Agent/timer chips and their detail balloon
  island.*             Timer notification island
  settings.*           Settings window
src-tauri/src/         Backend (Rust)
  main.rs              Windows, global shortcuts, tray, commands
  search.rs            Merges every provider into one ranked list
  apps.rs, files.rs, recent.rs, winlist.rs   Apps, files, recent files, open windows
  calc.rs, convert.rs  Calculator, units and currencies
  clipboard.rs, snippets.rs, selection.rs    Clipboard history, snippets, selected-text capture
  ai.rs                AI through the claude / codex CLIs
  agents.rs            Reads Claude Code and Codex sessions
  agent_chips.rs       Chip strip above the launcher and the detail balloon
  timers.rs, island.rs Timers, reminders and the notification island
  layout.rs            Window layouts
  media.rs, player.rs  Windows media session and the mini player
  system.rs, procs.rs, plugins.rs, usage.rs, settings.rs
  win.rs               Win32 helpers (DWM, windows, input, shell)
plugins/README.md      Plugin format
.github/workflows/     Release pipeline
```

**Design choices:**
- **Native look:** each popup (launcher, player, chips, balloon, notifications) is its own native window, so Windows draws the 8 px rounded corners, the shadow and the Acrylic/Mica backdrop.
- **Instant appearance:** windows are created up front and cloaked, so they appear instantly without flashing.
- **Memory:** all windows share a single WebView2 renderer process to keep memory low.
