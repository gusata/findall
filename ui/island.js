// Uma notificação em ilha. O Rust (island.rs) posiciona e anima a janela; aqui só desenha,
// conta os 6s sem interação pra virar pílula e repassa os botões.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const me = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();

const slot = Number(new URLSearchParams(location.search).get("i"));
const isl = document.getElementById("isl");
const q = (c) => isl.querySelector(c);
const IDLE_MS = 6000;

const ICON = {
  timer: '<svg viewBox="0 0 24 24"><circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5l3-3M10 2.5h4"/></svg>',
  bell: '<svg viewBox="0 0 24 24"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0"/></svg>',
};

let id = null;
let idle = null;
let hover = false;

function arm() {
  clearTimeout(idle);
  if (!id || hover || isl.classList.contains("compact")) return;
  idle = setTimeout(() => setCompact(true), IDLE_MS);
}

function setCompact(on) {
  isl.classList.toggle("compact", on);
  // A pílula tem a largura do conteúdo (medida com ele já no formato novo).
  const width = on ? Math.ceil(isl.getBoundingClientRect().width) : 0;
  invoke("island_compact", { slot, compact: on, width });
  if (!on) arm();
}

me.listen("island", ({ payload }) => {
  const n = payload.note;
  id = n.id;
  isl.hidden = false;
  isl.classList.remove("compact");
  q(".ic").innerHTML = n.reminder ? ICON.bell : ICON.timer;
  q(".ti").textContent = n.title;
  q(".su").textContent = n.sub;
  hover = false;
  requestAnimationFrame(() => requestAnimationFrame(() => {
    invoke("island_ready", { slot, id });
    arm();
  }));
});

me.listen("island-clear", () => {
  id = null;
  clearTimeout(idle);
  isl.hidden = true;
});

isl.addEventListener("mouseenter", () => { hover = true; clearTimeout(idle); });
isl.addEventListener("mouseleave", () => { hover = false; arm(); });
isl.addEventListener("click", (e) => {
  if (isl.classList.contains("compact")) return setCompact(false);
  if (e.target.closest(".b1")) invoke("island_action", { slot, what: "ok" });
  else if (e.target.closest(".b2")) invoke("island_action", { slot, what: "snooze" });
});

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
