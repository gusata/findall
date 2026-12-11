# FindAll

Launcher para Windows 11: aperte **Alt+Espaço**, digite e pronto. Abre apps, arquivos e pastas, faz contas, converte unidades, guarda o histórico do clipboard, cola snippets, organiza janelas, conversa com a IA e mostra seus agentes de IA (Claude Code e Codex) trabalhando.

## Instalar

Baixe o instalador `FindAll_x.y.z_x64-setup.exe` na [página de releases](../../releases/latest) e rode. Ele instala só para o seu usuário (não pede administrador) e o FindAll fica na bandeja do sistema.

> O instalador ainda não é assinado digitalmente, então o Windows SmartScreen pode avisar "O Windows protegeu o computador". Clique em **Mais informações → Executar assim mesmo**.

Requisitos: Windows 10 ou 11 (64 bits) com o WebView2 (já vem no Windows 11; o instalador baixa se faltar).

## O que dá pra fazer

| Digite | O que acontece |
|---|---|
| nome de app, arquivo ou pasta | abre (Ctrl ↵ mostra na pasta, ⇧ ↵ abre como admin) |
| `2+2*3`, `10 km em mi`, `100 usd em brl` | calculadora e conversões |
| `cb` | histórico do clipboard |
| `;` | snippets (com `{date}`, `{time}`, `{clipboard}`, `{cursor}`, `{input:Nome}`) |
| `?` pergunta | pergunta à IA |
| `>` comando | roda no PowerShell |
| `kill` | encerra processos |
| `janela` | organiza a janela ativa (metades, terços, próximo monitor...) |
| `agentes` | sessões do Claude Code e Codex abertas |
| `timer 25m foco` | timer com contagem regressiva e aviso no topo da tela |
| `lembrar 15:00 reunião` | lembrete |
| `g`, `yt`... + texto | busca na web |

- **Ctrl K** (ou →) abre o menu de ações do item selecionado.
- **Alt+Shift+V** abre direto o histórico do clipboard.
- **Alt+Shift+Espaço** com um texto selecionado em qualquer app: corrigir, traduzir, resumir, deixar formal... e colar de volta no lugar.
- Com o launcher aberto, os agentes de IA e os timers aparecem como chips acima da busca (**Ctrl ↑** leva o foco até eles).

## IA

A IA usa as CLIs que você já tem instaladas e logadas: [Claude Code](https://claude.com/claude-code) (`claude`) ou [Codex](https://github.com/openai/codex) (`codex`). O FindAll não pede login nem chave de API.

## Configurações

Clique com o botão direito no ícone da bandeja → **Configurações**, ou digite "configurações" no launcher. Os dados ficam em `%APPDATA%\com.findall.launcher`.

## Compilar

Precisa de [Rust](https://rustup.rs) e [Node.js](https://nodejs.org).

```
npm install
npm run dev     # desenvolvimento
npm run build   # gera o instalador em src-tauri/target/release/bundle/nsis/
```
