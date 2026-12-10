const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const input = $("q");
const list = $("results");
const panel = $("panel");
const answer = $("answer");
const footer = $("footer");

let items = [];
let sel = 0;
let seq = 0;
let confirmId = null;
let ai = null; // conversa: { id, label, session, busy, last, turns: [{ prompt, text, error }] }
let aiSeq = 0;
let toastTimer = null;
const icons = new Map(); // chave → dataURL | null
const pendingIcons = new Set();

const KIND = {
  app: "Aplicativo", file: "Arquivo", folder: "Pasta", calc: "Calculadora", convert: "Conversão",
  cmd: "Comando", web: "Web", term: "Terminal", clip: "Área de transferência", kill: "Processo",
  ai: "IA", plugin: "Plugin", window: "Janela", snippet: "Snippet",
};
const PLACEHOLDER = input.placeholder;
const CONVERSATION_TTL = 2 * 60 * 1000; // conversa parada some depois disso

function hints(it) {
  if (it.confirm && confirmId === it.id) return [["↵", "Confirmar"], ["Esc", "Cancelar"]];
  switch (it.action.type) {
    case "open":
      return it.kind === "web" ? [["↵", "Abrir"]] : [["↵", "Abrir"], ["Ctrl ↵", "Mostrar na pasta"], ["⇧ ↵", "Admin"]];
    case "shell": return [["↵", "Abrir"]];
    case "copy": return [["↵", "Copiar"]];
    case "paste": return [["↵", "Colar"], ["⇧ ↵", "Só copiar"]];
    case "fill": return [["↵ / Tab", "Completar"]];
    case "ai": return [["↵", "Perguntar"]];
    case "kill": return [["↵", "Encerrar"]];
    case "window": return [["↵", "Alternar"]];
    default: return [["↵", "Executar"]];
  }
}

// ---------- render ----------

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

function color(name) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `hsl(${h} 55% 45%)`;
}

let rafPending = false;
function scheduleRender() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => { rafPending = false; render(); });
}

function loadIcon(key) {
  if (pendingIcons.has(key)) return;
  pendingIcons.add(key);
  invoke("icon", { key }).then((src) => {
    icons.set(key, src || null);
    pendingIcons.delete(key);
    scheduleRender();
  });
}

function iconEl(it) {
  const d = el("div", "icon");
  if (it.icon) {
    const src = icons.get(it.icon);
    if (src) {
      const img = el("img");
      img.src = src;
      d.append(img);
      d.classList.add("img");
      return d;
    }
    if (src === undefined) loadIcon(it.icon);
  }
  if (it.glyph) {
    d.textContent = it.glyph;
    d.classList.add("glyph");
    return d;
  }
  d.textContent = (it.title[0] || "?").toUpperCase();
  d.style.background = color(it.title);
  return d;
}

function setFooter(label, keys, isError = false) {
  footer.hidden = false;
  footer.classList.toggle("error", isError);
  $("label").textContent = label;
  $("hints").replaceChildren(
    ...keys.map(([k, t]) => {
      const s = el("span");
      s.append(el("kbd", null, k), t);
      return s;
    })
  );
}

function updateGlow() {
  syncPlayer();
  const hint = !ai && input.value.trimStart().startsWith("?");
  panel.classList.toggle("ai-hint", hint);
  panel.classList.toggle("ai-busy", !!ai && ai.busy);
  panel.classList.toggle("ai-done", !!ai && !ai.busy && !lastTurn()?.error);
}

function render() {
  updateGlow();
  if (toastTimer) return; // mensagem de erro na tela

  if (ai) {
    list.replaceChildren();
    answer.hidden = false;
    renderAnswer();
    const label = `✦ ${ai.label || "IA"}${ai.turns.length > 1 ? ` · ${ai.turns.length} mensagens` : ""}`;
    if (ai.busy) setFooter(`${label} · respondendo`, [["Esc", "Parar"]]);
    else if (input.value.trim()) setFooter(label, [["↵", "Enviar"], ["Esc", "Sair da conversa"]]);
    else setFooter(label, [["↵", "Copiar última resposta"], ["Esc", "Sair"]], !!lastTurn()?.error);
    return;
  }

  answer.hidden = true;
  list.replaceChildren(
    ...items.map((it, i) => {
      const li = el("li", i === sel ? "sel" : "");
      const confirming = it.confirm && confirmId === it.id;
      if (confirming) li.classList.add("confirm");
      const text = el("div", "text");
      text.append(
        el("div", it.kind === "calc" || it.kind === "convert" ? "title big" : "title", it.title),
        el("div", "subtitle", confirming ? "Enter de novo para confirmar" : it.subtitle)
      );
      li.append(iconEl(it), text);
      if (i === sel) li.append(el("span", "enter-key", "↵"));
      li.onmousemove = () => { if (sel !== i) { sel = i; render(); } };
      li.onclick = (e) => run(it, modifier(e));
      return li;
    })
  );
  list.querySelector(".sel")?.scrollIntoView({ block: "nearest" });

  const cur = items[sel];
  if (cur) setFooter(KIND[cur.kind] || "", hints(cur));
  else footer.hidden = true;
}

// ---------- markdown mínimo ----------

const esc = (s) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
const fmt = (s) =>
  s.replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
    .replace(/(^|\W)\*([^*\s][^*]*)\*/g, "$1<i>$2</i>");

function md(src) {
  return src
    .split("```")
    .map((part, i) => {
      if (i % 2) return `<pre><code>${esc(part.replace(/^[\w+#-]*\n/, ""))}</code></pre>`;
      return esc(part)
        .split("\n")
        .map((line) => {
          const h = line.match(/^#{1,4}\s+(.*)/);
          if (h) return `<div class="h">${fmt(h[1])}</div>`;
          const li = line.match(/^\s*([-*]|\d+\.)\s+(.*)/);
          if (li) return `<div class="li"><span>${/\d/.test(li[1]) ? li[1] : "•"}</span><div>${fmt(li[2])}</div></div>`;
          return line.trim() ? `<p>${fmt(line)}</p>` : "";
        })
        .join("");
    })
    .join("");
}

function lastTurn() {
  return ai?.turns[ai.turns.length - 1];
}

function renderAnswer() {
  const stick = answer.scrollTop + answer.clientHeight >= answer.scrollHeight - 8;
  let html = "";
  ai.turns.forEach((t, i) => {
    if (i) html += `<hr />`;
    html += `<div class="q">${esc(t.prompt)}</div>`;
    if (t.error) html += `<p class="err">${esc(t.error)}</p>`;
    else if (t.text) html += md(t.text);
  });
  const t = lastTurn();
  if (ai.busy) html += `<p class="dots">${t.text ? "" : "pensando"}</p>`;
  answer.innerHTML = html;
  if (stick) answer.scrollTop = answer.scrollHeight;
}

// ---------- ações ----------

async function update() {
  const text = input.value;
  const mine = ++seq;
  const res = await invoke("query", { text });
  if (mine !== seq) return; // resposta atrasada de uma digitação antiga
  items = res;
  sel = 0;
  confirmId = null;
  render();
}

function modifier(e) {
  if (e.ctrlKey) return "folder";
  if (e.shiftKey) return items[sel]?.action.type === "paste" ? "copy" : "admin";
  return null;
}

async function run(it, mod) {
  if (!it) return;
  if (it.confirm && confirmId !== it.id) {
    confirmId = it.id;
    return render();
  }
  confirmId = null;
  const a = it.action;
  if (a.type === "fill") {
    input.value = a.value;
    return update();
  }
  if (a.type === "ai") return ask(a.value);
  if (a.type === "paste" && mod === "copy") {
    return invoke("execute", { id: it.id, action: { type: "copy", value: a.value }, modifier: null }).catch(() => {});
  }
  invoke("execute", { id: it.id, action: a, modifier: mod }).catch(() => {}); // erros chegam via "toast"
}

/// Começa uma conversa, ou continua a atual (mesma sessão da CLI).
async function ask(prompt) {
  prompt = prompt.trim();
  if (!prompt) return;
  if (ai?.busy) invoke("ai_cancel");
  const id = ++aiSeq;
  if (!ai) ai = { label: "", session: null, turns: [] };
  Object.assign(ai, { id, busy: true, last: Date.now() });
  ai.turns.push({ prompt, text: "", error: null });
  input.value = "";
  input.placeholder = "Continue a conversa…  (Esc sai)";
  render();
  try {
    ai.label = await invoke("ask", { id, prompt, session: ai.session });
  } catch (e) {
    if (ai?.id === id) {
      lastTurn().error = String(e);
      ai.busy = false;
    }
  }
  render();
}

function stopAi() {
  if (!ai?.busy) return;
  invoke("ai_cancel");
  ai.busy = false;
  if (!lastTurn().text) lastTurn().error = "Cancelado";
}

function leaveAi() {
  if (!ai) return;
  stopAi();
  ai = null;
  input.placeholder = PLACEHOLDER;
}

listen("ai-chunk", ({ payload }) => {
  if (ai?.id !== payload.id) return;
  lastTurn().text += payload.text;
  scheduleRender();
});

listen("ai-done", ({ payload }) => {
  if (ai?.id !== payload.id) return;
  const t = lastTurn();
  if (payload.text != null) t.text = payload.text;
  t.error = payload.error;
  if (payload.session) ai.session = payload.session;
  ai.busy = false;
  ai.last = Date.now();
  render();
});

function reset() {
  leaveAi();
  input.value = "";
  items = [];
  sel = 0;
  confirmId = null;
  render();
}

// ---------- teclado ----------

function clearToast() {
  if (!toastTimer) return;
  clearTimeout(toastTimer);
  toastTimer = null;
}

input.addEventListener("input", () => {
  clearToast(); // digitar descarta o aviso de erro na hora
  if (ai) return render(); // na conversa, o texto é a próxima pergunta
  updateGlow(); // responde na hora, sem esperar a busca
  update();
});

input.addEventListener("keydown", (e) => {
  if (e.key !== "Shift" && e.key !== "Control" && e.key !== "Alt") clearToast();
  const cur = items[sel];
  switch (e.key) {
    case "ArrowDown":
    case "ArrowUp":
      e.preventDefault();
      if (!ai && items.length) {
        sel = (sel + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
        confirmId = null;
        render();
      }
      break;
    case "Tab":
      e.preventDefault();
      if (cur?.action.type === "fill") run(cur);
      break;
    case "Enter":
      e.preventDefault();
      if (ai) {
        const next = input.value.trim();
        if (next) ask(next);
        else if (!ai.busy && lastTurn()?.text) {
          invoke("execute", { id: "ai", action: { type: "copy", value: lastTurn().text }, modifier: null });
        }
        return;
      }
      run(cur, modifier(e));
      break;
    case "Escape":
      e.preventDefault();
      if (confirmId) { confirmId = null; render(); }
      else if (ai?.busy) { stopAi(); render(); }
      else if (ai) { leaveAi(); input.value = ""; update(); }
      else if (input.value) reset();
      else invoke("hide");
      break;
  }
});

// ---------- player de música (janela própria, controlada pelo Rust) ----------

let playerHidden = false;
function syncPlayer() {
  const hide = !!ai; // na conversa com a IA o player sai de cena
  if (hide === playerHidden) return;
  playerHidden = hide;
  invoke("player_hidden", { hidden: hide });
}

// ---------- janela ----------

// A janela acompanha a altura do conteúdo.
new ResizeObserver(() => {
  invoke("resize", { height: Math.ceil(panel.getBoundingClientRect().height) });
}).observe(panel);

// Ao fechar, limpa (a próxima abertura já aparece zerada). Resposta de IA fica.
// Não usa o "blur" da página: clicar no player tira o foco por um instante sem fechar nada.
listen("hidden", () => { if (!ai) reset(); });

listen("opened", ({ payload }) => {
  invoke("ack", { token: payload.token }); // "estou viva": senão o Rust recarrega a página
  panel.classList.remove("enter");
  void panel.offsetWidth;
  panel.classList.add("enter");
  const prefill = payload.prefill;
  // Conversa parada há um tempo: começa limpo.
  if (ai && !ai.busy && Date.now() - ai.last > CONVERSATION_TTL) reset();
  if (prefill) {
    leaveAi();
    input.value = prefill;
    update();
  }
  input.focus();
  if (prefill || ai) input.setSelectionRange(input.value.length, input.value.length);
  else input.select();
});

listen("toast", ({ payload }) => {
  clearTimeout(toastTimer);
  toastTimer = null;
  setFooter(`⚠ ${payload}`, [], true);
  toastTimer = setTimeout(() => { toastTimer = null; render(); }, 3500);
});

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
