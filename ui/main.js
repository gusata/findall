const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const input = $("q");
const list = $("results");
const panel = $("panel");
const answer = $("answer");
const footer = $("footer");
const scope = $("scope");

let items = [];
let sel = 0;
let seq = 0;
let confirmId = null;
let ai = null; // conversa: { id, label, session, busy, last, replace, turns: [{ prompt, text, error }] }
// Modos locais (a lista vem do JS, não da busca):
let menu = null; // menu de ações: { item, query, actions }
let ctx = null; // texto para a IA: { text, kind: "selection" | "clip" | "file", label }
let ask_ = null; // pergunta ao usuário: { label, submit(valor), cancel() }
// Faixa de agentes (chips acima do launcher; as janelas são do Rust, o estado é daqui):
let chips = []; // slots: { kind: "agent" | "more", id, row, n }
let chipFocus = null; // índice do chip com o foco do teclado
let chipOpen = null; // id do agente com o balão aberto
let chipAction = 0; // ação selecionada no balão
let chipRefocus = null; // depois de dispensar: { index, id } — o foco vai pro vizinho
let aiSeq = 0;
let toastTimer = null;
const icons = new Map(); // chave → dataURL | null
const pendingIcons = new Set();

const KIND = {
  app: "Aplicativo", file: "Arquivo", folder: "Pasta", calc: "Calculadora", convert: "Conversão",
  cmd: "Comando", web: "Web", term: "Terminal", clip: "Área de transferência", kill: "Processo",
  ai: "IA", plugin: "Plugin", window: "Janela", snippet: "Snippet", layout: "Organizar janela",
  action: "Ação", agent: "Agente de IA", timer: "Timer",
};
const PINNABLE = new Set(["app", "cmd", "snippet", "layout", "plugin"]);
const PLACEHOLDER = input.placeholder;
const CONVERSATION_TTL = 2 * 60 * 1000; // conversa parada some depois disso

function hints(it) {
  if (it.confirm && confirmId === it.id) return [["↵", "Confirmar"], ["Esc", "Cancelar"]];
  if (it.local) return it.hints || [["↵", "Executar"], ["Esc", "Voltar"]];
  if (it.kind === "timer") return baseHints(it);
  return [...baseHints(it), ["Ctrl K", "Ações"]];
}

function baseHints(it) {
  switch (it.action.type) {
    case "open":
      return it.kind === "web" ? [["↵", "Abrir"]] : [["↵", "Abrir"], ["Ctrl ↵", "Mostrar na pasta"], ["⇧ ↵", "Admin"]];
    case "shell": return [["↵", "Abrir"]];
    case "copy": return [["↵", "Copiar"]];
    case "paste":
    case "snippet": return [["↵", "Colar"], ["⇧ ↵", "Só copiar"]];
    case "fill": return [["↵ / Tab", "Completar"]];
    case "ai": return [["↵", "Perguntar"]];
    case "kill": return [["↵", "Encerrar"]];
    case "window": return [["↵", "Alternar"]];
    case "arrange": return [["↵", "Aplicar"]];
    case "agent": return [["↵", "Ir para o terminal"]];
    case "timer": return it.meta?.alt ? [["↵", "Iniciar"], ["Tab", "Lembrete"]] : [["↵", it.action.value.reminder ? "Criar lembrete" : "Iniciar"]];
    case "timer_cancel": return [["↵", "Cancelar"]];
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

// Ícones de traço (os glifos de texto não têm um bom relógio/sino).
const GLYPH_SVG = {
  timer: '<svg viewBox="0 0 24 24"><circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5l3-3M10 2.5h4"/></svg>',
  bell: '<svg viewBox="0 0 24 24"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0"/></svg>',
};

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
  if (it.glyph?.startsWith("svg:")) {
    d.innerHTML = GLYPH_SVG[it.glyph.slice(4)] || "";
    d.classList.add("glyph", "svg");
    return d;
  }
  if (it.glyph) {
    d.textContent = it.glyph;
    d.classList.add("glyph");
    if (it.tone) d.classList.add(`tone-${it.tone}`);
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
  const hint = !ai && !menu && !ask_ && (!!ctx || input.value.trimStart().startsWith("?"));
  panel.classList.toggle("ai-hint", hint);
  panel.classList.toggle("ai-busy", !!ai && ai.busy);
  panel.classList.toggle("ai-done", !!ai && !ai.busy && !lastTurn()?.error);
}

function renderScope() {
  let text = "";
  if (ask_) text = ask_.label;
  else if (menu) text = `Ações · ${menu.item.title}`;
  else if (ctx && !ai) text = ctx.chip;
  scope.hidden = !text;
  scope.textContent = text;
}

function render() {
  updateGlow();
  renderScope();
  if (toastTimer) return; // mensagem na tela

  if (ai) {
    list.replaceChildren();
    answer.hidden = false;
    renderAnswer();
    const label = `✦ ${ai.label || "IA"}${ai.turns.length > 1 ? ` · ${ai.turns.length} mensagens` : ""}`;
    if (ai.busy) setFooter(`${label} · respondendo`, [["Esc", "Parar"]]);
    else if (input.value.trim()) setFooter(label, [["↵", "Enviar"], ["Esc", "Sair da conversa"]]);
    else if (lastTurn()?.error) setFooter(label, [["Esc", "Sair"]], true);
    else if (ai.replace) setFooter(label, [["↵", "Colar no lugar"], ["⇧ ↵", "Copiar"], ["Esc", "Sair"]]);
    else setFooter(label, [["↵", "Copiar"], ["Ctrl ↵", "Colar"], ["Esc", "Sair"]]);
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
        el("div", "subtitle", confirming ? "Enter de novo para confirmar" : it.pinned ? `Fixado · ${it.subtitle}` : it.subtitle)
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
  if (chipFocus != null) {
    const s = chips[chipFocus];
    if (s?.kind === "more") setFooter("Agentes de IA", [["↵", "Ver todos"], ["Esc", "Voltar"]]);
    else if (s?.kind === "timer") {
      setFooter("Timer", [["↵", s.timer?.paused != null ? "Retomar" : "Pausar"], ["Del", "Cancelar"], ["Esc", "Voltar"]]);
    } else setFooter("Agente de IA", [["↵", "Ir para o terminal"], ["Ctrl K", "Ações"], ["Del", "Dispensar"], ["Esc", "Voltar"]]);
  } else if (cur) setFooter(KIND[cur.kind] || "", hints(cur));
  else if (ask_) setFooter(ask_.label, [["↵", "Confirmar"], ["Esc", "Cancelar"]]);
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
  if (localMode()) return refreshLocal();
  const res = await invoke("query", { text });
  if (mine !== seq || localMode()) return; // resposta atrasada de uma digitação antiga
  items = res;
  sel = 0;
  confirmId = null;
  render();
}

function modifier(e) {
  if (e.ctrlKey) return "folder";
  if (e.shiftKey) return ["paste", "snippet"].includes(items[sel]?.action.type) ? "copy" : "admin";
  return null;
}

async function run(it, mod) {
  if (!it) return;
  if (it.confirm && confirmId !== it.id) {
    confirmId = it.id;
    return render();
  }
  confirmId = null;
  if (it.local) return it.run(mod);
  perform(it, mod);
}

/// Executa a ação principal de um item da busca (sem a etapa de confirmação).
function perform(it, mod) {
  const a = it.action;
  if (a.type === "snippet") return runSnippet(it, mod);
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
async function ask(prompt, opts = {}) {
  prompt = prompt.trim();
  if (!prompt) return;
  if (ai?.busy) invoke("ai_cancel");
  const id = ++aiSeq;
  if (!ai) ai = { label: "", session: null, turns: [], replace: false };
  if (opts.replace != null) ai.replace = opts.replace;
  Object.assign(ai, { id, busy: true, last: Date.now() });
  ai.turns.push({ prompt: opts.display || prompt, text: "", error: null });
  ctx = null;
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
  menu = null;
  ctx = null;
  ask_ = null;
  input.placeholder = PLACEHOLDER;
  input.value = "";
  items = [];
  sel = 0;
  confirmId = null;
  render();
}

// ---------- modos locais: menu de ações, texto para a IA, perguntas ----------

const fold = (s) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
const oneLine = (s) => s.split(/\s+/).filter(Boolean).join(" ");
const baseName = (p) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop();
const exec = (id, action, modifier = null) => invoke("execute", { id, action, modifier }).catch(() => {});

function localMode() {
  return !!(menu || ask_ || (ctx && !ai));
}

function localItem(a, i) {
  return { local: true, kind: "action", id: `loc:${i}:${a.title}`, subtitle: "", action: { type: "local" }, ...a };
}

function refreshLocal() {
  const q = fold(input.value.trim());
  if (ask_) items = [];
  else if (menu) items = menu.actions.filter((a) => !q || fold(a.title).includes(q));
  else if (ctx) items = textActions(input.value.trim());
  sel = 0;
  confirmId = null;
  render();
}

/// Pede um texto ao usuário dentro do próprio launcher (renomear, campos de snippet).
function askUser(label, initial, submit, cancel) {
  menu = null;
  ask_ = { label, submit, cancel };
  input.placeholder = label;
  input.value = initial;
  refreshLocal();
  input.focus();
  const dot = initial.lastIndexOf(".");
  input.setSelectionRange(0, dot > 0 ? dot : initial.length); // nome sem a extensão
}

function backToSearch(query) {
  menu = null;
  ask_ = null;
  input.placeholder = PLACEHOLDER;
  input.value = query;
  return update();
}

const PRIMARY = {
  open: "Abrir", shell: "Abrir", copy: "Copiar", paste: "Colar", snippet: "Colar", run: "Executar no terminal",
  system: "Executar", kill: "Encerrar", window: "Alternar para a janela", arrange: "Aplicar", fill: "Completar",
  ai: "Perguntar", agent: "Ir para o terminal", kill_pid: "Encerrar",
};

const WINDOW_LAYOUTS = [
  ["left", "Metade esquerda", "◧"], ["right", "Metade direita", "◨"], ["maximize", "Maximizar", "⬜"],
  ["almost", "Quase tela cheia", "▣"], ["center", "Centralizar", "◫"],
  ["next-monitor", "Mover para o próximo monitor", "⇥"], ["minimize", "Minimizar", "▁"],
];

function actionsFor(it) {
  const a = it.action;
  const out = [];
  const add = (title, glyph, run, extra = {}) => out.push({ title, glyph, run, ...extra });
  const query = menu?.query ?? input.value;

  add(PRIMARY[a.type] || "Executar", "↵", (mod) => perform(it, mod), { confirm: it.confirm, subtitle: it.title });

  const path = a.type === "open" && /^([a-zA-Z]:\\|\\\\)/.test(a.value) ? a.value : null;
  if (path) {
    add("Mostrar na pasta", "📂", () => exec(it.id, a, "folder"));
    if (it.kind === "file") add("Abrir com…", "⧉", () => exec(it.id, { type: "open_with", value: path }));
    if (it.kind === "app" || /\.(exe|bat|cmd|msi|ps1)$/i.test(path)) {
      add("Abrir como administrador", "🛡", () => exec(it.id, a, "admin"));
    }
    if (it.kind !== "app") {
      add("Abrir terminal aqui", ">_", () => exec(it.id, { type: "terminal_at", value: path }));
      add("Copiar caminho", "⎘", () => exec(it.id, { type: "copy", value: path }), { subtitle: path });
      add("Copiar nome", "⎘", () => exec(it.id, { type: "copy", value: baseName(path) }));
    }
    if (it.kind === "file") {
      add("Perguntar à IA sobre o arquivo", "✦", async () => {
        try {
          const text = await invoke("read_text", { path });
          menu = null;
          startContext({ text, kind: "file", label: baseName(path) });
        } catch (e) {
          toast(String(e));
        }
      });
    }
    if (it.kind !== "app") {
      add("Renomear…", "✎", () => {
        const old = baseName(path);
        askUser("Renomear", old, (name) => {
          name = name.trim();
          if (!name || name === old) return backToSearch(query);
          exec(it.id, { type: "rename", value: { path, name } });
        }, () => backToSearch(query));
      });
    }
    add("Propriedades", "ⓘ", () => exec(it.id, { type: "properties", value: path }));
    if (it.kind !== "app") {
      add("Mover para a lixeira", "🗑", () => exec(it.id, { type: "trash", value: path }), { confirm: true });
    }
  } else if (a.type === "open") {
    add("Copiar link", "⎘", () => exec(it.id, { type: "copy", value: a.value }), { subtitle: a.value });
  }

  if (a.type === "window") {
    for (const [how, title, glyph] of WINDOW_LAYOUTS) {
      add(title, glyph, () => exec(it.id, { type: "arrange", value: { hwnd: a.value, how } }));
    }
    add("Fechar janela", "✕", () => exec(it.id, { type: "close_window", value: a.value }));
  }

  if (a.type === "paste" || a.type === "snippet") add("Só copiar", "⎘", () => perform(it, "copy"));
  if (a.type === "copy") add("Colar na janela anterior", "⎀", () => exec(it.id, { type: "paste", value: a.value }));
  if (a.type === "paste" || a.type === "copy") {
    add("Usar com a IA", "✦", () => {
      menu = null;
      startContext({ text: a.value, kind: "clip", label: it.kind === "clip" ? "Clipboard" : it.title });
    });
  }
  if (it.kind === "clip") {
    add("Remover do histórico", "🗑", async () => {
      await invoke("forget_clip", { text: a.value });
      backToSearch(query);
    });
  }

  if (a.type === "agent" && it.meta) {
    const m = it.meta;
    const resume = m.cli === "claude" ? `claude --resume ${m.session}` : `codex resume ${m.session}`;
    add("Abrir pasta do projeto", "📂", () => exec(it.id, { type: "open", value: m.cwd }), { subtitle: m.cwd });
    add("Terminal na pasta do projeto", ">_", () => exec(it.id, { type: "terminal_at", value: m.cwd }));
    add("Copiar comando para retomar", "⎘", () => exec(it.id, { type: "copy", value: resume }), { subtitle: resume });
    add("Tirar da barra de agentes", "✕", async () => {
      await invoke("agent_dismiss", { id: a.value });
      closeMenu();
    }, { subtitle: "Volta a aparecer quando o status mudar" });
    add(`Encerrar ${m.cliLabel}`, "⏻", () => exec(it.id, { type: "kill_pid", value: m.pid }), {
      confirm: true, subtitle: `Fecha o processo ${m.pid} (a conversa fica salva)`,
    });
  }

  if (PINNABLE.has(it.kind) || it.id.startsWith("webkw:")) {
    add(it.pinned ? "Desafixar" : "Fixar no topo", "📌", async () => {
      const on = await invoke("toggle_pin", { id: it.id });
      await backToSearch(query);
      toast(on ? "📌 Fixado: aparece sempre no topo quando buscar" : "Desafixado", false);
    }, { subtitle: it.pinned ? "Volta para a ordem normal" : "Sempre primeiro quando aparecer na busca" });
  }
  return out.map(localItem);
}

function openMenu(it) {
  menu = { item: it, query: input.value, actions: [] };
  menu.actions = actionsFor(it);
  input.value = "";
  input.placeholder = "Buscar ação…  (Esc volta)";
  refreshLocal();
}

async function closeMenu() {
  const { item, query } = menu;
  await backToSearch(query);
  const i = items.findIndex((x) => x.id === item.id);
  if (i > 0) {
    sel = i;
    render();
  }
}

// ---------- texto para a IA ----------

const TEXT_ACTIONS = [
  { title: "Corrigir ortografia e gramática", glyph: "✓", replace: true,
    prompt: "Corrija ortografia, gramática e pontuação do texto. Mantenha o idioma, o tom, a formatação e as quebras de linha." },
  { title: "Melhorar a escrita", glyph: "✎", replace: true,
    prompt: "Reescreva o texto para ficar mais claro e fluido, no mesmo idioma e com o mesmo sentido." },
  { title: "Traduzir para inglês", glyph: "⇄", replace: true, prompt: "Traduza o texto para inglês." },
  { title: "Traduzir para português", glyph: "⇄", replace: true, prompt: "Traduza o texto para português do Brasil." },
  { title: "Deixar mais formal", glyph: "◆", replace: true, prompt: "Reescreva o texto num tom mais formal e profissional." },
  { title: "Deixar mais casual", glyph: "◇", replace: true, prompt: "Reescreva o texto num tom mais casual e amigável." },
  { title: "Encurtar", glyph: "↤", replace: true, prompt: "Reescreva o texto de forma mais curta, mantendo o essencial." },
  { title: "Resumir", glyph: "≡", file: true, prompt: "Resuma o texto em poucos tópicos." },
  { title: "Explicar", glyph: "?", file: true, prompt: "Explique o texto de forma simples." },
  { title: "Responder a esta mensagem", glyph: "↩", replace: true,
    prompt: "Escreva uma resposta curta e educada para esta mensagem, no mesmo idioma." },
];

function startContext(c) {
  leaveAi();
  menu = null;
  ask_ = null;
  const words = c.text.trim().split(/\s+/).length;
  const icon = { selection: "✂", clip: "📋", file: "📄" }[c.kind];
  c.label ||= c.kind === "selection" ? "Seleção" : "Clipboard";
  c.chip = `${icon} ${c.label} · ${words} ${words === 1 ? "palavra" : "palavras"}`;
  ctx = c;
  scope.title = oneLine(c.text).slice(0, 300);
  input.value = "";
  input.placeholder = c.kind === "file" ? "O que fazer com o arquivo? Escolha ou pergunte…" : "O que fazer com o texto? Escolha ou escreva uma instrução…";
  refreshLocal();
}

function textActions(typed) {
  const q = fold(typed);
  const target = ctx.kind === "selection" ? "Resultado substitui a seleção" : "Resultado pode ser colado na janela anterior";
  const sub = (replace) => (replace && ctx.kind !== "file" ? target : "Resposta aparece aqui");
  const list = TEXT_ACTIONS.filter((a) => (ctx.kind !== "file" || a.file) && (!q || fold(a.title).includes(q)));
  const out = list.map((a) => ({
    title: a.title, glyph: a.glyph, subtitle: sub(a.replace),
    run: () => askWith(a.prompt, a.title, !!a.replace),
  }));
  if (typed) {
    const custom = { title: typed, glyph: "✦", subtitle: "Instrução livre", run: () => askWith(typed, typed, ctx.kind === "selection") };
    if (list.length) out.push(custom);
    else out.unshift(custom);
  }
  const hints = [["↵", "Executar"], ["Esc", "Cancelar"]];
  return out.map((a, i) => localItem({ ...a, kind: "ai", hints }, i));
}

function askWith(instruction, display, replace) {
  const c = ctx;
  const what = c.kind === "file" ? `Arquivo "${c.label}"` : "Texto";
  let prompt = `${instruction}\n\n${what}:\n"""\n${c.text}\n"""`;
  if (replace) prompt += "\n\nSe a instrução transforma o texto, responda somente com o texto resultante: sem aspas, sem introdução e sem comentários.";
  input.placeholder = PLACEHOLDER;
  ask(prompt, { display: `${display} · ${c.label}`, replace: replace && c.kind !== "file" });
}

/// Resposta pronta para colar: sem a cerca de código quando ela embrulha tudo.
function cleanAnswer(text) {
  const s = text.trim();
  const fence = s.match(/^```[\w+#-]*\n([\s\S]*?)\n?```$/);
  return fence ? fence[1] : s;
}

// ---------- snippets com campos ----------

function runSnippet(it, mod) {
  let text = it.action.value;
  const labels = [...new Set([...text.matchAll(/\{input:([^}]*)\}/g)].map((m) => m[1]))];
  const query = input.value;
  const next = (i) => {
    if (i >= labels.length) return exec(it.id, { type: "snippet", value: text }, mod);
    const step = labels.length > 1 ? ` (${i + 1}/${labels.length})` : "";
    askUser(`${it.title} · ${labels[i] || "valor"}${step}`, "", (v) => {
      text = text.split(`{input:${labels[i]}}`).join(v);
      next(i + 1);
    }, () => backToSearch(query));
  };
  next(0);
}

// ---------- faixa de agentes (chips acima do launcher) ----------

const CHIP_STATUS = { waiting: "Esperando você", busy: "Trabalhando", done: "Terminou" };
const resumeCommand = (r) => (r.cli === "claude" ? `claude --resume ${r.session}` : `codex resume ${r.session}`);
// Ações do balão de cada chip, na mesma ordem do balão (balloon.js → MENUS).
function chipActions(s) {
  if (s?.kind === "agent") {
    const r = s.row;
    return [
      () => exec(`agent:${r.id}`, { type: "agent", value: r.id }),
      () => exec(`agent:${r.id}`, { type: "open", value: r.cwd }),
      () => exec(`agent:${r.id}`, { type: "copy", value: resumeCommand(r) }),
      () => dismissChip(s.id),
    ];
  }
  if (s?.kind === "timer") {
    return [
      () => invoke("timer_toggle", { id: s.id }),
      () => invoke("timer_add", { id: s.id, ms: 5 * 60 * 1000 }),
      () => dismissChip(s.id),
    ];
  }
  return [];
}

function syncChips() {
  invoke("chips_state", { open: chipOpen, focused: chipFocus, action: chipAction }).catch(() => {});
}

function closeChips() {
  chipFocus = null;
  chipOpen = null;
  chipAction = 0;
  syncChips();
}

function focusChip(i) {
  if (!chips.length) return;
  chipFocus = (i + chips.length) % chips.length;
  const s = chips[chipFocus];
  chipOpen = s.kind === "more" ? null : s.id;
  chipAction = 0;
  syncChips();
  render();
}

function showAllAgents() {
  closeChips();
  leaveAi();
  menu = null;
  ask_ = null;
  ctx = null;
  input.placeholder = PLACEHOLDER;
  input.value = "agentes ";
  update();
}

/// Del num chip: agente sai da faixa, timer é cancelado.
function dismissChip(id) {
  const index = chips.findIndex((s) => s.id === id);
  const kind = chips[index]?.kind;
  // O foco passa pro vizinho quando chegar a lista SEM esse agente (pode chegar antes uma
  // lista antiga, de outra atualização, ainda com ele).
  if (chipFocus != null) chipRefocus = { index, id };
  chipOpen = null;
  invoke(kind === "timer" ? "timer_cancel" : "agent_dismiss", { id });
}

/// Item do launcher equivalente ao agente (pro menu de ações, Ctrl K).
function agentItem(r) {
  const status = r.notice === "done" && r.status === "idle" ? "done" : r.status;
  return {
    id: `agent:${r.id}`, kind: "agent", title: r.name, subtitle: CHIP_STATUS[status] || "Parado",
    glyph: { waiting: "!", busy: "●", done: "✓" }[status] || "○", tone: status, confirm: false, pinned: false,
    action: { type: "agent", value: r.id },
    meta: { cwd: r.cwd, session: r.session, pid: r.pid, cli: r.cli, cliLabel: r.cli === "claude" ? "Claude Code" : "Codex" },
  };
}

function chipKey(e) {
  const s = chips[chipFocus];
  const handled = () => e.preventDefault();
  switch (e.key) {
    case "ArrowLeft": handled(); return focusChip(chipFocus - 1);
    case "ArrowRight": handled(); return focusChip(chipFocus + 1);
    case "ArrowUp":
    case "ArrowDown":
      handled();
      if (chipOpen) {
        const n = chipActions(s).length;
        chipAction = (chipAction + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
        syncChips();
      }
      return;
    case "Enter":
      handled();
      if (s?.kind === "more") return showAllAgents();
      chipActions(s)[chipAction]?.();
      return;
    case "Delete":
      handled();
      if (s && s.kind !== "more") dismissChip(s.id);
      return;
    case "Escape":
      handled();
      closeChips();
      return render();
  }
  if (e.ctrlKey && e.key.toLowerCase() === "k" && s?.kind === "agent") {
    handled();
    const it = agentItem(s.row);
    closeChips();
    return openMenu(it);
  }
  if (e.key.length === 1 && !e.ctrlKey && !e.altKey) {
    closeChips(); // digitar volta pra busca (a tecla vai pro input normalmente)
    render();
  }
}

listen("chips", ({ payload }) => {
  chips = payload;
  if (chipRefocus && !chips.some((c) => c.id === chipRefocus.id)) {
    const i = chipRefocus.index;
    chipRefocus = null;
    if (chips.length) focusChip(Math.min(i, chips.length - 1));
    else { closeChips(); render(); }
    return;
  }
  if (chipRefocus) return; // ainda é a lista antiga
  // O Rust já fecha o balão de um agente que sumiu; aqui só acompanha.
  let changed = false;
  if (chipOpen && !chips.some((c) => c.id === chipOpen)) { chipOpen = null; changed = true; }
  if (chipFocus != null && chipFocus >= chips.length) { chipFocus = chips.length ? chips.length - 1 : null; changed = true; }
  if (changed) { syncChips(); render(); }
  else if (chipFocus != null) render(); // o rodapé depende do chip (timer pausado ↔ rodando)
});

listen("chip-click", ({ payload }) => {
  if (payload.kind === "more") return showAllAgents();
  if (chipOpen === payload.id) {
    chipOpen = null;
    chipFocus = null;
  } else {
    chipOpen = payload.id;
    if (chipFocus != null) chipFocus = payload.slot;
  }
  chipAction = 0;
  syncChips();
  render();
});

listen("chip-action", ({ payload }) => {
  chipAction = payload.index;
  const s = chips.find((c) => c.id === chipOpen);
  if (payload.run && s) return chipActions(s)[payload.index]?.();
  syncChips();
});

// ---------- teclado ----------

function clearToast() {
  if (!toastTimer) return;
  clearTimeout(toastTimer);
  toastTimer = null;
}

input.addEventListener("input", () => {
  clearToast(); // digitar descarta o aviso de erro na hora
  if (ai) return render(); // na conversa, o texto é a próxima pergunta
  if (localMode()) return refreshLocal();
  updateGlow(); // responde na hora, sem esperar a busca
  update();
});

input.addEventListener("keydown", (e) => {
  if (e.key !== "Shift" && e.key !== "Control" && e.key !== "Alt") clearToast();
  if (chipFocus != null) return chipKey(e);
  if (e.ctrlKey && e.key === "ArrowUp" && !ai && chips.length) {
    e.preventDefault();
    return focusChip(0);
  }
  const cur = items[sel];
  if (!ai && !menu && !ask_ && cur && !cur.local) {
    const atEnd = input.selectionStart === input.value.length && input.selectionEnd === input.value.length;
    if ((e.ctrlKey && e.key.toLowerCase() === "k") || (e.key === "ArrowRight" && atEnd && !e.shiftKey)) {
      e.preventDefault();
      return openMenu(cur);
    }
  }
  if (menu && e.key === "ArrowLeft" && !input.value) {
    e.preventDefault();
    return closeMenu();
  }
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
      else if (cur?.meta?.alt) run(items.find((i) => i.id === cur.meta.alt));
      break;
    case "Enter":
      e.preventDefault();
      if (ai) {
        const next = input.value.trim();
        if (next) ask(next);
        else if (!ai.busy && lastTurn()?.text) {
          const paste = ai.replace ? !e.shiftKey : e.ctrlKey;
          const value = cleanAnswer(lastTurn().text);
          invoke("execute", { id: "ai", action: { type: paste ? "paste" : "copy", value }, modifier: null });
        }
        return;
      }
      if (ask_) {
        const { submit } = ask_;
        ask_ = null;
        return submit(input.value);
      }
      run(cur, modifier(e));
      break;
    case "Escape":
      e.preventDefault();
      if (chipOpen) { closeChips(); render(); }
      else if (confirmId) { confirmId = null; render(); }
      else if (ask_) { const { cancel } = ask_; ask_ = null; cancel(); }
      else if (menu) closeMenu();
      else if (ctx?.kind === "selection") invoke("hide");
      else if (ctx) { ctx = null; input.placeholder = PLACEHOLDER; input.value = ""; update(); }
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
  if (hide) { chipFocus = null; chipOpen = null; } // a faixa de agentes também (o Rust esconde)
  invoke("player_hidden", { hidden: hide });
}

// ---------- janela ----------

// A janela acompanha a altura do conteúdo. O Rust devolve até onde ela pode ir (o launcher
// fica no meio da tela; em tela pequena a lista inteira não cabe): a lista e a resposta da IA
// encolhem pra caber e rolam.
let maxHeight = Infinity;
function fit() {
  for (const box of [list, answer]) {
    const cap = box === list ? 468 : 460;
    box.style.maxHeight = "";
    const other = panel.getBoundingClientRect().height - box.getBoundingClientRect().height;
    box.style.maxHeight = `${Math.max(80, Math.min(cap, maxHeight - other))}px`;
  }
}
new ResizeObserver(async () => {
  const max = await invoke("resize", { height: Math.ceil(panel.getBoundingClientRect().height) });
  if (typeof max !== "number") return;
  maxHeight = max;
  fit(); // estável: se nada mudar de tamanho, o observador não dispara de novo
}).observe(panel);
listen("opened", () => { maxHeight = Infinity; }); // outro monitor, outra altura

// Ao fechar, limpa (a próxima abertura já aparece zerada). Resposta de IA fica.
// Não usa o "blur" da página: clicar no player tira o foco por um instante sem fechar nada.
listen("hidden", () => {
  chipFocus = null;
  chipOpen = null;
  chipAction = 0;
  if (!ai) reset();
});

listen("opened", ({ payload }) => {
  invoke("ack", { token: payload.token }); // "estou viva": senão o Rust recarrega a página
  panel.classList.remove("enter");
  void panel.offsetWidth;
  panel.classList.add("enter");
  const prefill = payload.prefill;
  // Conversa parada há um tempo: começa limpo.
  if (ai && !ai.busy && Date.now() - ai.last > CONVERSATION_TTL) reset();
  if (payload.selection) {
    reset();
    startContext({ text: payload.selection, kind: "selection" });
  } else if (prefill) {
    reset();
    leaveAi();
    input.value = prefill;
    update();
  }
  input.focus();
  if (prefill || ai || ctx) input.setSelectionRange(input.value.length, input.value.length);
  else input.select();
});

function toast(msg, isError = true) {
  clearTimeout(toastTimer);
  toastTimer = null;
  render();
  setFooter(isError ? `⚠ ${msg}` : msg, [], isError);
  toastTimer = setTimeout(() => { toastTimer = null; render(); }, isError ? 3500 : 1800);
}
listen("toast", ({ payload }) => toast(payload));

// Agentes mudaram: atualiza a lista na tela, mantendo a seleção.
listen("agents", async () => {
  if (ai || localMode() || !items.some((it) => it.kind === "agent")) return;
  const selected = items[sel]?.id;
  await update();
  const i = items.findIndex((it) => it.id === selected);
  if (i > 0) { sel = i; render(); }
});

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
