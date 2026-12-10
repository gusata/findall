// Popup do player. Quem decide quando aparecer, sumir e animar é o Rust (player.rs);
// aqui só desenha o que chega pelo evento "media" e manda os cliques.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const player = document.getElementById("player");
const q = (c) => player.querySelector(c);
let media = null;

const clock = (ms) => {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

function render() {
  if (!media) return;
  player.classList.toggle("playing", media.playing);
  q(".track").textContent = media.title;
  q(".by").textContent = [media.artist, media.app].filter(Boolean).join(" · ");
  const img = q(".art img");
  if (media.art) { if (img.getAttribute("src") !== media.art) img.src = media.art; }
  else img.removeAttribute("src");
  q("[data-a=prev]").disabled = !media.can_prev;
  q("[data-a=next]").disabled = !media.can_next;

  const bar = q(".prog i");
  const timed = media.duration != null;
  q(".time").textContent = timed ? `${clock(media.position)} / ${clock(media.duration)}` : "";
  const pct = timed ? (100 * media.position) / media.duration : 0;
  // Anda suave entre as leituras; pulo (troca de faixa, seek) vai direto.
  const prev = parseFloat(bar.style.width) || 0;
  bar.classList.toggle("run", media.playing && pct >= prev && pct - prev < 5);
  bar.style.width = `${pct}%`;
}

listen("media", ({ payload }) => {
  media = payload;
  render();
});

player.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b || b.disabled) return;
  const action = b.dataset.a;
  if (action === "toggle" && media) { media.playing = !media.playing; render(); } // resposta imediata
  invoke("media_control", { action }).catch(() => {});
});

function applySettings(s) {
  document.body.className = `fx-${s.effect}`;
}
invoke("get_settings").then(applySettings);
listen("settings-changed", ({ payload }) => applySettings(payload));
