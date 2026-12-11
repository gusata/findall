const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const FIELDS = ["hotkey", "clipboard_hotkey", "ai_hotkey", "effect", "currency", "ai"];
const CHECKS = ["autostart", "clipboard_history", "web_fallback", "agents_bar"];

function webRow(w = { key: "", name: "", url: "" }) {
  const tr = document.createElement("tr");
  for (const f of ["key", "name", "url"]) {
    const td = document.createElement("td");
    const input = document.createElement("input");
    input.dataset.f = f;
    input.value = w[f];
    td.append(input);
    tr.append(td);
  }
  const td = document.createElement("td");
  const x = document.createElement("button");
  x.className = "x";
  x.textContent = "✕";
  x.onclick = () => tr.remove();
  td.append(x);
  tr.append(td);
  $("web").append(tr);
}

function snippetRow(s = { key: "", name: "", text: "" }) {
  const box = document.createElement("div");
  box.className = "snippet";
  const key = Object.assign(document.createElement("input"), { placeholder: "chave", value: s.key });
  const name = Object.assign(document.createElement("input"), { placeholder: "nome", value: s.name });
  const text = Object.assign(document.createElement("textarea"), { placeholder: "texto", value: s.text, rows: 2 });
  const x = Object.assign(document.createElement("button"), { className: "x", textContent: "✕", onclick: () => box.remove() });
  key.dataset.f = "key";
  name.dataset.f = "name";
  text.dataset.f = "text";
  box.append(key, name, x, text);
  $("snippets").append(box);
}

function status(msg, err = false) {
  $("status").textContent = msg;
  $("status").className = err ? "err" : "";
}

async function load() {
  const s = await invoke("get_settings");
  for (const f of FIELDS) $(f).value = s[f];
  for (const c of CHECKS) $(c).checked = s[c];
  $("folders").value = s.folders.join("\n");
  $("web").replaceChildren();
  s.web.forEach(webRow);
  $("snippets").replaceChildren();
  s.snippets.forEach(snippetRow);

  const info = await invoke("app_info");
  $("clis").textContent = info.clis.length
    ? `Encontrado: ${info.clis.map((c) => c.label).join(", ")}. A pergunta roda pela CLI, usando a sua assinatura e o seu login.`
    : "Nenhuma CLI encontrada. Instale o Claude Code (claude) ou o Codex (codex) e faça login nele.";
  $("everything").textContent = info.everything
    ? `Everything detectado: a busca de arquivos cobre o disco todo. (${info.files} itens no índice próprio, usado se o Everything não responder.)`
    : `${info.files} arquivos no índice. Dica: instale o Everything + es.exe para buscar no disco inteiro.`;
  $("plugins").textContent = info.plugins.length
    ? `Carregados: ${info.plugins.join(", ")}`
    : "Nenhum plugin carregado.";
}

$("addWeb").onclick = () => webRow();
$("addSnippet").onclick = () => snippetRow();

$("openPlugins").onclick = () => invoke("run_system", { cmd: "plugins" });

$("reindex").onclick = async () => {
  await invoke("run_system", { cmd: "reindex" });
  status("Reindexando em segundo plano…");
  setTimeout(load, 2500);
};

$("save").onclick = async () => {
  const s = await invoke("get_settings");
  for (const f of FIELDS) s[f] = $(f).value.trim();
  for (const c of CHECKS) s[c] = $(c).checked;
  s.currency = s.currency.toUpperCase();
  s.folders = $("folders").value.split("\n").map((l) => l.trim()).filter(Boolean);
  s.web = [...$("web").children]
    .map((tr) => Object.fromEntries([...tr.querySelectorAll("input")].map((i) => [i.dataset.f, i.value.trim()])))
    .filter((w) => w.key && w.url);
  s.snippets = [...$("snippets").children]
    .map((box) => Object.fromEntries([...box.querySelectorAll("[data-f]")].map((i) => [i.dataset.f, i.dataset.f === "text" ? i.value : i.value.trim()])))
    .filter((x) => x.key && x.text)
    .map((x) => ({ ...x, name: x.name || x.key }));
  try {
    await invoke("save_settings", { settings: s });
    status("Salvo ✓");
  } catch (e) {
    status(String(e), true);
  }
};

load();
