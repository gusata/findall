# FindAll para Windows: prompt para o Claude Design

Cole tudo abaixo da linha no Claude Design.

---

Quero redesenhar a interface de um app que já existe e funciona. Recrie fielmente **todas as telas e todos os estados** descritos abaixo como ponto de partida editável, com dados de exemplo realistas. Depois eu vou ajustar o visual aí e trazer o resultado de volta para o código. Por isso, preciso que o design continue **implementável em HTML + CSS puro** (sem framework), mantenha os nomes das variáveis CSS listadas e respeite as restrições da seção 2.

## 1. O que é o produto

"FindAll" é um launcher para **Windows 11**, inspirado no Spotlight/Raycast do macOS. Ele fica na bandeja do sistema e abre com **Alt+Espaço** como uma barra de busca flutuante no terço superior da tela. Por ele dá para:

- abrir apps, arquivos e pastas;
- fazer contas, conversões de unidade e de moeda;
- usar o histórico do clipboard e os snippets (textos prontos);
- buscar na web por atalhos (`yt lofi`);
- rodar comandos do sistema e do terminal, encerrar processos e alternar ou organizar janelas;
- conversar com IA pela CLI do Claude Code ou do Codex (sem login próprio);
- acompanhar os **agentes de IA** que estão rodando na máquina.

Tem 4 superfícies:

1. o **launcher** (a barra principal);
2. o **player de música** (popup que sai de baixo do launcher);
3. a **mini-barra de agentes** (canto inferior direito da tela);
4. a janela de **Configurações**.

Toda a interface está em **português do Brasil**. O tom é direto e curto.

## 2. Restrições que não mudam

- **Cantos:** são os nativos do Windows 11 (~8px, desenhados pelo sistema). Não proponha raio maior nem recorte por CSS: já foi testado e rejeitado porque fica serrilhado. Todo elemento que encosta na borda da janela usa raio de 8px.
- **Fundo:** acrylic (desfoque nativo do Windows) por padrão, com opções Mica e sólido. O CSS só põe por cima uma tinta translúcida (`--tint`). Desenhe pensando em vidro fosco sobre o papel de parede.
- **Sombra e borda:** a sombra da janela é a nativa do Windows. Não desenhe sombras próprias em volta das janelas.
- **Sem animação de fade** ao abrir ou fechar: a janela aparece e some na hora. Só o conteúdo pode ter uma entrada mínima (hoje: 110ms, translateY de -3px para 0, com opacidade).
- **Tamanho da janela:** a janela tem o tamanho exato do conteúdo e a altura acompanha a lista. O launcher tem **680px de largura fixa**.
- **Tema:** claro e escuro seguem o Windows. Desenhe os dois.
- **Fontes:** Segoe UI Variable Text / Segoe UI. Código em Cascadia Code / Consolas.
- **Brilho de IA:** um anel de gradiente cônico girando na borda, no estilo Apple Intelligence. Foi aprovado e fica.
- **Teclado primeiro:** tudo funciona sem mouse. As dicas de tecla aparecem no rodapé.

## 3. Tokens atuais (CSS)

Launcher, player e mini-barra (`style.css`):

```css
/* escuro (padrão) */
--text: #f3f3f6;  --muted: #a0a0ab;  --faint: #6f6f7a;
--line: rgba(255,255,255,.08);  --hover: rgba(255,255,255,.06);
--sel: #2f6fed;  /* item selecionado: fundo azul sólido, texto branco */
--code: rgba(0,0,0,.3);  --danger: #e5484d;
--solid: #1d1d22;            /* fundo quando o efeito é "sólido" */
--tint: rgba(22,22,26,.158); /* tinta sobre acrylic/mica */

/* claro */
--text: #1b1b1f;  --muted: #5d5d68;  --faint: #8d8d97;
--line: rgba(0,0,0,.08);  --hover: rgba(0,0,0,.05);  --code: rgba(0,0,0,.06);
--solid: #f7f7f9;  --tint: rgba(250,250,252,.6);

/* status de agentes */
--busy: #4c8dff;  --waiting: #f5a524;  --done: #30a46c;

/* gradiente do brilho de IA */
#8d9fff, #bc82f3, #f5b9ea, #ff6778, #ffba71, #c686ff
```

Configurações (`settings.css`):

```css
--bg: #1b1b20; --card: #24242b; --text: #ececf1; --muted: #9b9ba6; --line: #34343d; --accent: #2f6fed; --err: #e5484d;
/* claro */ --bg: #f4f4f7; --card: #fff; --text: #1b1b1f; --muted: #62626d; --line: #dcdce3;
```

## 4. Launcher: anatomia

Janela de 680px de largura, de cima para baixo:

**4.1 Barra de busca** (60px de altura, padding de 0 18px, gap de 12px)
- Ícone de lupa à esquerda (22px, traço de 2px, cor `--muted`).
- **Etiqueta de contexto** opcional entre a lupa e o input. É uma pílula de 12.5px, cor `--muted`, fundo `--hover`, borda `--line`, largura máxima de 260px com reticências. Aparece em modos especiais, por exemplo:
  - `Ações · Visual Studio Code` (menu de ações)
  - `✂ Seleção · 42 palavras` (IA com o texto selecionado)
  - `📄 relatorio.txt · 380 palavras`
  - `📋 Clipboard · 12 palavras`
  - `Renomear`
  - `Email · Nome (1/2)` (campo de snippet)
- Input de 21px, peso 300, sem borda. O placeholder muda conforme o modo:
  - padrão: "Buscar apps, arquivos, contas…  (? pergunta à IA)"
  - menu: "Buscar ação…  (Esc volta)"
  - seleção: "O que fazer com o texto? Escolha ou escreva uma instrução…"
  - conversa: "Continue a conversa…  (Esc sai)"

**4.2 Lista de resultados** (aparece quando há resultados; borda superior `--line`, padding de 6px, altura máxima de 468px com rolagem invisível)
- Cada item tem 50px de altura, padding de 0 10px, raio de 8px e gap de 12px. Da esquerda para a direita:
  - **Ícone** de 32×32: imagem real do app ou arquivo, *ou* um glifo num quadrado `--hover` com raio de 8px, *ou* a letra inicial num quadrado colorido (cor gerada pelo nome).
  - **Título** (14.5px). Em calculadora e conversão o título é grande: 19px, peso 600.
  - **Subtítulo** (12px, `--muted`). Se o item está fixado, o subtítulo começa com "Fixado · ".
  - Um "↵" à direita, só no item selecionado.
- Estados:
  - hover: fundo `--hover`;
  - **selecionado**: fundo `--sel` azul, texto branco, subtítulo branco a 78%;
  - **confirmando**: fundo `--danger` vermelho, com o subtítulo "Enter de novo para confirmar". Usado para desligar, encerrar processo e mandar para a lixeira.
- Cores de glifo por status (agentes): azul `busy`, laranja `waiting` em negrito, verde `done`, `--faint` para parado.

**4.3 Rodapé** (32px, borda superior, 12px, `--muted`)
- À esquerda, o tipo do item selecionado: Aplicativo, Arquivo, Pasta, Calculadora, Conversão, Comando, Web, Terminal, Área de transferência, Processo, IA, Plugin, Janela, Snippet, Organizar janela, Ação ou Agente de IA.
- À direita, as dicas de tecla. Cada uma é um `kbd` (11px, raio de 4px, fundo `--hover`, borda `--line`) seguido do texto. Exemplo para arquivo: `↵ Abrir`, `Ctrl ↵ Mostrar na pasta`, `⇧ ↵ Admin`, `Ctrl K Ações`.
- Também mostra avisos:
  - erro em vermelho, por 3.5s: "⚠ Não consegui abrir (erro 2)";
  - confirmação neutra, por 1.8s: "📌 Fixado: aparece sempre no topo quando buscar".

**4.4 Área de resposta da IA** (substitui a lista na conversa; padding de 14px 20px, 14px, line-height de 1.55, altura máxima de 460px, texto selecionável)
- Cada turno começa com a pergunta em `--muted` 12.5px e segue com a resposta em markdown simples: parágrafos, títulos em negrito, listas com "•" ou números, `código inline` em fundo `--code` e blocos de código com raio de 8px.
- Os turnos são separados por uma linha `--line`.
- "pensando…" com reticências piscando enquanto espera.
- Erro em vermelho.

**4.5 Brilho de IA** (sobreposto à janela inteira)
- Anel nítido de 1.5px mais um halo de 9px com desfoque de 14px, num gradiente cônico girando (3.5s por volta).
- Três intensidades:
  - prévia discreta ao digitar "?" ou no modo seleção (55% e 30%);
  - forte e "respirando" enquanto a IA responde (100%);
  - calmo quando a resposta está pronta (80% e 45%).

## 5. Launcher: telas e estados para desenhar

Desenhe cada uma com dados de exemplo:

1. **Fechado/vazio**: só a barra de busca (60px), sem lista e sem rodapé.
2. **Busca mista** ("vis"): Visual Studio Code (app), "Metade esquerda" (organizar janela), Vivaldi (janela aberta, "Janela aberta · vivaldi"), visao-geral.pdf (arquivo, "~\Documents\visao-geral.pdf"), "Buscar "vis" no Google" e "Perguntar ao Claude: vis" (✦).
3. **Calculadora** ("12*7+3"): título grande "87" com o subtítulo "12*7+3 =".
4. **Conversão** ("100 usd"): "R$ 512,30 BRL" em destaque. Também "10 km em mi".
5. **Clipboard** ("cb "): vários textos com "há 3 min · 4 linhas" e glifo 📋. Estado vazio: "Histórico vazio: copie algo primeiro".
6. **Snippets** (";"): lista com ";email · Olá, {cursor}…" e glifo ✂.
7. **Comandos do sistema**: Bloquear 🔒, Suspender 🌙, Desligar ⏻ (em confirmação vermelha), Reiniciar ↻, Esvaziar lixeira 🗑, Alternar modo escuro ◐, Configurações ⚙.
8. **Terminal** ("> git status"): um item "git status · Executar no PowerShell", com glifo ">_".
9. **Encerrar processo** ("kill chrome"): "Encerrar chrome.exe · 12 processos", glifo ✕.
10. **Organizar janela** ("janela "): 19 opções com glifos de layout (◧ ◨ ⬒ ⬓ ⬜ ▣ ◫ ⇥ ◰ ◳ ◱ ◲ ▌ █ ▐ ▁ ↺) e o subtítulo "Organizar janela · Documento — Word". Vale propor ícones melhores que esses glifos Unicode (mini-diagramas da tela).
11. **Agentes** ("agentes "):
    - "api-gateway" com "! Esperando você (permissão) · Escrevendo a resposta · gateway", em laranja;
    - "Refatorar login" com "● Trabalhando há 3 min · Editando auth.ts · plataforma", em azul;
    - "Git commit" com "✓ Terminou há 1 min · Obsidian Vault", em verde;
    - "obsidian-vault-69" com "○ Parado há 2 h", apagado.
    - Item de atalho na busca: "Agentes de IA · 7 abertos · 2 ativos · digite "agentes"" (glifo ◎).
12. **Menu de ações** (Ctrl+K ou → num item), com a etiqueta "Ações · relatorio.txt". Lista de ações com glifo:
    - Abrir ↵, Mostrar na pasta 📂, Abrir com… ⧉, Abrir terminal aqui >_, Copiar caminho ⎘, Copiar nome ⎘, Perguntar à IA sobre o arquivo ✦, Renomear… ✎, Propriedades ⓘ, Mover para a lixeira 🗑 (este com confirmação vermelha), Fixar no topo 📌.
    - Variações: janela aberta (layouts + Fechar janela), item do clipboard (Só copiar, Usar com a IA, Remover do histórico) e agente (Ir para o terminal, Abrir pasta do projeto, Copiar comando para retomar, Tirar da barra de agentes, Encerrar Claude Code).
    - Rodapé: `↵ Executar  Esc Voltar`.
13. **Pergunta inline** (renomear): etiqueta "Renomear", input já preenchido com "relatorio.txt" e "relatorio" selecionado, lista vazia, rodapé `↵ Confirmar  Esc Cancelar`. O mesmo layout serve para os campos de snippet ("Email · Nome (1/2)").
14. **IA com o texto selecionado** (atalho Alt+Shift+Espaço): etiqueta "✂ Seleção · 42 palavras", brilho de IA em prévia e as ações:
    - Corrigir ortografia e gramática ✓, Melhorar a escrita ✎, Traduzir para inglês ⇄, Traduzir para português ⇄, Deixar mais formal ◆, Deixar mais casual ◇, Encurtar ↤, Resumir ≡, Explicar ?, Responder a esta mensagem ↩.
    - Subtítulos: "Resultado substitui a seleção" ou "Resposta aparece aqui".
    - Se o texto digitado não casa com nenhuma ação, ele vira o primeiro item como "Instrução livre" (✦).
15. **Conversa com a IA respondendo**: brilho forte, a pergunta e a resposta chegando aos poucos, rodapé "✦ Claude · respondendo" com `Esc Parar`.
16. **Conversa com resposta pronta**: brilho calmo, markdown com lista e bloco de código.
    - Rodapé "✦ Claude · 2 mensagens" com `↵ Copiar  Ctrl ↵ Colar  Esc Sair`.
    - No modo seleção o rodapé é `↵ Colar no lugar  ⇧ ↵ Copiar  Esc Sair`.
17. **IA sem CLI instalada**: "Nenhuma CLI de IA encontrada · Instale e faça login no Claude Code (claude) ou no Codex (codex)".
18. **Aviso de erro** no rodapé (vermelho) e **aviso neutro** (fixado).

## 6. Player de música

Popup de **440×64px**, centralizado 8px abaixo do launcher. Só aparece com o launcher aberto e algo tocando. Desliza para fora de baixo do launcher em 240ms (desacelerando) e recolhe para dentro dele. Tem o mesmo acrylic e os mesmos cantos nativos. Some durante a conversa com a IA.

Da esquerda para a direita (padding de 0 10px 0 12px, gap de 12px):
- capa de 40×40 com raio de 6px;
- faixa (13.5px) e "Artista · Spotify" (12px, `--muted`);
- tempo "1:23 / 3:45" (11.5px, `--faint`, números tabulares);
- botões redondos: anterior (32px), play/pause (36px, ícone de 18px) e próxima (32px);
- uma linha de progresso de 2px colada na base, cor `--muted` a 70%.

Estados: tocando, pausado, sem capa, botão desabilitado (30% de opacidade) e música sem duração (sem tempo nem progresso).

## 7. Mini-barra de agentes

Janela de **340px de largura** e altura do conteúdo, no **canto inferior direito** do monitor principal, 12px acima da barra de tarefas e 12px da borda. Fica sempre por cima, **nunca pega o foco** e tem o mesmo acrylic e os mesmos cantos nativos. Só existe enquanto algum agente (Claude Code ou Codex) está trabalhando, esperando você ou terminou há pouco. Some quando não há nada para mostrar ou quando um app está em tela cheia.

- Lista com padding de 5px. Cada linha tem 46px, raio de 8px, hover `--hover` e gap de 10px:
  - indicador de 18px;
  - nome da sessão (13px);
  - subtítulo (11.5px);
  - tempo à direita (11px, `--faint`). No hover o tempo dá lugar a um botão ✕ redondo de 22px.
- Três estados de linha:
  - **Trabalhando**: ponto azul de 8px pulsando (onda que se expande). Subtítulo com a atividade: "Editando auth.ts · plataforma", "Rodando os testes", "Pensando", "Subagente: revisar PR".
  - **Esperando você**: círculo laranja com "!", respirando. Subtítulo em laranja: "Esperando você · permissão" ou "Esperando você · pergunta na tela".
  - **Terminou**: círculo verde com "✓" e o subtítulo verde "Terminou · Obsidian Vault".
- Ordem: esperando, trabalhando, terminou. No máximo 5 linhas; depois disso aparece uma linha de rodapé "+2 agentes · digite "agentes" no launcher" (11.5px, `--faint`).
- Clicar numa linha leva ao terminal do agente. O ✕ dispensa a linha.

Desenhe a barra com 1, 3 e 7 agentes, nos temas claro e escuro, sobre um papel de parede e sobre uma janela de código. Se quiser, proponha uma versão recolhida (pílula com pontos coloridos) que expande no hover.

## 8. Configurações

Janela normal do Windows (620×720, mínimo de 480×400), com barra de título nativa e "Configurações do FindAll". Conteúdo centralizado com largura máxima de 720px e padding de 24px.

- Título "Configurações" em 22px, peso 600.
- Seções em cartões (`--card`, borda `--line`, raio de 10px, padding de 16px, 14px entre cartões). Cada uma tem título em caixa alta, 13px, `--muted`, com letter-spacing.
- Campos com rótulo em cima; inputs com fundo `--bg`, borda `--line`, raio de 6px e foco em `--accent`.
- Rodapé fixo com o status ("Salvo ✓" ou erro em vermelho) e o botão azul **Salvar**.

Seções, em ordem:

1. **Atalhos**: "Abrir o launcher" (alt+space), "Histórico do clipboard" (alt+shift+v, vazio desliga) e "IA com o texto selecionado" (alt+shift+space). Dica: "Formato: `ctrl+shift+k`, `alt+space`, `super+k`…".
2. **Aparência e sistema**:
   - select "Fundo da janela" com Acrylic (desfoque), Mica (Windows 11) e Sólido;
   - checkbox "Abrir junto com o Windows";
   - checkbox "Guardar histórico do clipboard (só em memória)";
   - checkbox "Mostrar a barra de agentes de IA".
3. **Busca de arquivos**: textarea "Pastas indexadas (uma por linha)" e uma dica sobre o Everything ("Everything detectado: a busca cobre o disco todo…").
4. **Conversões e IA**: "Moeda padrão" (BRL), select "IA" com Automático, Claude Code e Codex, e a dica "Encontrado: Claude, Codex. A pergunta roda pela CLI, usando a sua assinatura e o seu login."
5. **Atalhos de busca na web**: tabela editável Chave | Nome | URL | ✕ com g/Google, yt/YouTube, gh/GitHub, w/Wikipedia, maps/Google Maps e tr/Google Tradutor, mais o botão fantasma "+ Adicionar" e o checkbox "Mostrar "Buscar na web" no fim dos resultados".
6. **Snippets**:
   - cada snippet é uma linha com chave (110px), nome e ✕, e um textarea embaixo;
   - botão "+ Novo snippet";
   - dica com as variáveis `{date}` `{time}` `{datetime}` `{weekday}` `{clipboard}` `{cursor}` `{input:Nome}`.
7. **Plugins**: "Carregados: Gerar UUID (uuid)" e os botões fantasma "Abrir pasta de plugins" e "Reindexar / recarregar".

As Configurações hoje são as mais "cruas" do app. Proponha um visual mais alinhado ao launcher, sem perder a simplicidade.

## 9. Interações e teclas (para os mockups mostrarem as dicas certas)

| Tecla | O que faz |
|---|---|
| `↑` `↓` | Navegar |
| `↵` | Ação principal |
| `Ctrl ↵` | Mostrar na pasta (arquivo) ou colar (resposta da IA) |
| `⇧ ↵` | Abrir como admin, ou "só copiar" em clipboard e snippets |
| `Tab` | Completar (palavra-chave) |
| `Ctrl K` ou `→` | Menu de ações; `Esc` ou `←` voltam |
| `Esc` | Cancela a confirmação, sai do modo ou da conversa, limpa a busca e fecha |
| Clique fora | Fecha |

Prefixos de busca: `?` IA, `>` terminal, `;` snippets, `cb` clipboard, `kill` processos, `janela` layouts, `agentes`, palavras-chave web (`yt`, `g`…) e palavras-chave de plugins.

## 10. O que eu quero de volta

- Todas as telas das seções 5 a 8, nos temas **escuro e claro**, em tamanho real (1×), sobre papel de parede para mostrar o acrylic.
- Uma página de **componentes**: item de lista em todos os estados, kbd, etiqueta de contexto, ícones e glifos, as linhas da mini-barra, botões e campos das configurações.
- **Tokens** finais como variáveis CSS, com os mesmos nomes de hoje (`--text`, `--muted`, `--faint`, `--line`, `--hover`, `--sel`, `--danger`, `--tint`, `--solid`, `--busy`, `--waiting`, `--done`…). Pode criar novos, mas diga quais substituem quais.
- Medidas explícitas (alturas, paddings, raios, tamanhos de fonte), para eu passar para o CSS sem adivinhar.
- Liberdade para melhorar hierarquia, ícones (trocar emojis e glifos Unicode por um conjunto coerente), densidade e microinterações. Mas respeite a seção 2 e mantenha a sensação de "abre instantâneo, some instantâneo".
