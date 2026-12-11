// Um chip da faixa de agentes. Quem decide posição, visibilidade e conteúdo é o Rust
// (agent_chips.rs); aqui só desenha o que chega e avisa quando terminou de desenhar.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
// Só os eventos mandados pra esta janela (o listen global recebe os de todas).
const me = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();

const slot = Number(new URLSearchParams(location.search).get("i"));
const chip = document.getElementById("chip");
const ini = chip.querySelector(".ini");
const clock = chip.querySelector(".clock");
let timer = null; // timer mostrado (a contagem anda aqui, sem depender do Rust)

/// Tempo que falta: "24:12", "5:03", "1:02:03".
function fmtLeft(ms) {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
const leftOf = (t) => (t.paused != null ? t.paused : t.ends_at - Date.now());
function tick() {
  if (timer) clock.textContent = fmtLeft(leftOf(timer));
}
setInterval(tick, 250);

const STOP = new Set(["de", "da", "do", "das", "dos", "e", "a", "o", "as", "os", "em", "no", "na", "para", "pra", "com", "the", "of", "and", "to"]);

/// "Corrigir testes do checkout" → "CT"; "api-gateway" → "AG".
function initials(name) {
  const words = name.split(/[\s\-_.·/]+/).filter((w) => /^\p{L}/u.test(w) && !STOP.has(w.toLowerCase()));
  if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
  const w = words[0] || name.replace(/[^\p{L}\p{N}]/gu, "") || "?";
  return w.slice(0, 2).toUpperCase();
}

const STATUS = { waiting: "esperando você", busy: "trabalhando", done: "terminou" };

function render(p) {
  const s = p.slot;
  if (!s) {
    chip.hidden = true;
    return;
  }
  chip.hidden = false;
  timer = s.kind === "timer" ? s.timer : null;
  if (timer) {
    chip.className = timer.paused != null ? "timer paused" : "timer";
    tick();
    const name = timer.label || "Timer";
    chip.title = `${name} · ${timer.paused != null ? "pausado" : "termina às " + new Date(timer.ends_at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}`;
  } else if (s.kind === "more") {
    chip.className = "more";
    ini.textContent = `+${s.n}`;
    chip.title = `Mais ${s.n} agentes`;
  } else {
    const r = s.row;
    const status = r.notice === "done" && r.status === "idle" ? "done" : r.status;
    chip.className = status;
    ini.textContent = initials(r.name);
    chip.title = `${r.name} · ${STATUS[status] || status}`;
  }
  chip.classList.toggle("open", p.open || p.focused);
  if (p.enter) {
    chip.classList.remove("enter");
    void chip.offsetWidth;
    chip.classList.add("enter");
  }
}

me.listen("chip", ({ payload }) => {
  render(payload);
  // Dois quadros: garante que o conteúdo novo já foi pintado antes de a janela aparecer.
  requestAnimationFrame(() => requestAnimationFrame(() => invoke("chip_ready", { slot })));
});

chip.addEventListener("click", () => invoke("chip_click", { slot }));

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
