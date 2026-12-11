// Balão de detalhes do chip aberto. O Rust posiciona (crescendo pra cima) e o launcher decide
// qual agente e qual ação estão selecionados; aqui só desenha e repassa cliques.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
// Só os eventos mandados pra esta janela (o listen global recebe os de todas).
const me = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();

const panel = document.getElementById("panel");
const box = document.getElementById("balloon");
const q = (c) => box.querySelector(c);
let current = null;

const ICON = {
  term: '<svg viewBox="0 0 24 24"><rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M7 9.5l3 2.5-3 2.5M12.5 15H17"/></svg>',
  folder: '<svg viewBox="0 0 24 24"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/></svg>',
  copy: '<svg viewBox="0 0 24 24"><rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/></svg>',
  x: '<svg viewBox="0 0 24 24"><path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/></svg>',
  pause: '<svg viewBox="0 0 24 24"><path d="M9 6v12M15 6v12"/></svg>',
  play: '<svg viewBox="0 0 24 24"><path d="M8 5.5v13l10-6.5z"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 6v12M6 12h12"/></svg>',
  timer: '<svg viewBox="0 0 24 24"><circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5l3-3M10 2.5h4"/></svg>',
};
// Mesma ordem que o launcher usa pra executar (main.js → chipActions).
const MENUS = {
  agent: [
    ["term", "Ir para o terminal", "↵"],
    ["folder", "Abrir pasta do projeto", ""],
    ["copy", "Copiar comando para retomar", ""],
    ["x", "Dispensar", "Del"],
  ],
  timer: [
    ["pause", "Pausar", "↵"],
    ["plus", "+5 min", ""],
    ["x", "Cancelar", "Del"],
  ],
};

function ago(ms) {
  if (!ms) return "";
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  if (s < 86400) return `${Math.floor(s / 3600)} h`;
  return `${Math.floor(s / 86400)} d`;
}

/// Tempo que falta: "24:12", "1:02:03".
function fmtLeft(ms) {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
const hhmm = (ms) => new Date(ms).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });

function fmtTotal(ms) {
  const s = Math.round(ms / 1000), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), ss = s % 60;
  if (h) return m ? `${h} h ${m} min` : `${h} h`;
  if (m) return ss ? `${m} min ${ss} s` : `${m} min`;
  return `${ss} s`;
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

// O menu só é recriado quando troca de tipo (agente ↔ timer); fora isso, só a seleção muda.
// Recriar os itens a cada atualização (o hover já dispara uma) trocava o elemento entre o
// mousedown e o mouseup, e o clique se perdia.
let menuKind = null;
let menuItems = [];
function buildMenu(kind) {
  if (menuKind === kind) return;
  menuKind = kind;
  menuItems = MENUS[kind].map(([icon, text, key], i) => {
    const li = el("li");
    li.innerHTML = ICON[icon];
    li.append(el("span", "label", text), el("span", "key", key));
    li.onmouseenter = () => {
      if (!li.classList.contains("sel")) invoke("balloon_action", { index: i, run: false });
    };
    li.onclick = () => invoke("balloon_action", { index: i, run: true });
    return li;
  });
  q(".menu").replaceChildren(...menuItems);
}

let timer = null; // timer do balão (a contagem anda aqui)

function tickTimer() {
  if (!timer) return;
  const left = timer.paused != null ? timer.paused : timer.ends_at - Date.now();
  q(".time").textContent = fmtLeft(left);
  q(".bar i").style.width = `${Math.min(100, Math.max(0, (1 - left / timer.total) * 100))}%`;
}

function renderAgent(r) {
  timer = null;
  const status = r.notice === "done" && r.status === "idle" ? "done" : r.status;
  box.className = status;
  q(".dot").innerHTML = "";
  q(".name").textContent = r.name;
  q(".time").dataset.since = r.since;
  q(".time").textContent = ago(r.since);
  const label = { waiting: "Esperando você", busy: "Trabalhando", done: "Terminou" }[status] || "Parado";
  q(".status").textContent = `${label} · ${r.cli === "codex" ? "Codex" : "Claude Code"}`;
  q(".bar").hidden = true;

  const ask = q(".ask");
  ask.hidden = status !== "waiting";
  ask.textContent = r.question || "Esperando você no terminal";

  const acts = r.recent?.length ? r.recent : r.activity ? [{ text: r.activity, at: 0 }] : [];
  q(".acts").replaceChildren(
    ...acts.slice(0, 3).map((a) => {
      const li = el("li");
      const w = el("span", "w", ago(a.at));
      w.dataset.since = a.at;
      li.append(el("span", "t", a.text), w);
      return li;
    })
  );
  buildMenu("agent");
}

function renderTimer(t) {
  timer = t;
  const paused = t.paused != null;
  box.className = paused ? "timer paused" : "timer";
  q(".dot").innerHTML = ICON.timer;
  q(".name").textContent = t.label || "Timer";
  delete q(".time").dataset.since;
  q(".status").textContent = paused
    ? `Pausado · Timer de ${fmtTotal(t.total)}`
    : `Termina às ${hhmm(t.ends_at)} · Timer de ${fmtTotal(t.total)}`;
  q(".bar").hidden = false;
  q(".ask").hidden = true;
  q(".acts").replaceChildren();
  buildMenu("timer");
  // Pausar ↔ Retomar
  const first = menuItems[0];
  first.innerHTML = paused ? ICON.play : ICON.pause;
  first.append(el("span", "label", paused ? "Retomar" : "Pausar"), el("span", "key", "↵"));
  tickTimer();
}

function render(p) {
  current = p.id;
  if (p.timer) renderTimer(p.timer);
  else renderAgent(p.row);
  menuItems.forEach((li, i) => li.classList.toggle("sel", i === p.action));

  if (p.enter) {
    box.classList.remove("enter");
    void box.offsetWidth;
    box.classList.add("enter");
  }
  report();
}

/// Mede o conteúdo: o Rust ajusta a altura (crescendo pra cima) e só então mostra.
function report() {
  if (!current) return;
  invoke("balloon_ready", { height: Math.ceil(panel.getBoundingClientRect().height), id: current });
}

me.listen("balloon", ({ payload }) => render(payload));
new ResizeObserver(report).observe(panel);

setInterval(() => {
  for (const t of box.querySelectorAll("[data-since]")) t.textContent = ago(Number(t.dataset.since));
}, 1000);
setInterval(tickTimer, 250);

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
