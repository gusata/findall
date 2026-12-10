# Plugins

Cada plugin é uma pasta dentro de `%APPDATA%\com.spotlight.launcher\plugins\` (atalho: digite
"plugins" no launcher) com um `plugin.json`:

```json
{
  "name": "Gerar UUID",
  "keyword": "uuid",
  "description": "Gera UUIDs v4.",
  "command": "node",
  "args": ["main.js"]
}
```

Quando a busca começa com `keyword` (ex.: `uuid 3`), o launcher roda
`command args... "<resto da busca>"` dentro da pasta do plugin e lê do **stdout** um array JSON:

```json
[
  { "title": "texto principal", "subtitle": "opcional", "glyph": "🧩", "action": { "type": "copy", "value": "..." } }
]
```

Tipos de `action`:

| type    | value                         | o que faz                                    |
|---------|-------------------------------|----------------------------------------------|
| `open`  | caminho, atalho ou URL        | abre pelo shell                              |
| `copy`  | texto                         | copia                                        |
| `paste` | texto                         | copia e cola na janela anterior              |
| `run`   | comando                       | roda no PowerShell                           |
| `fill`  | texto                         | troca o texto da busca                       |
| `ai`    | pergunta                      | pergunta para a IA                           |

Regras: o processo tem 5 s para responder; `command` precisa ser um executável no PATH
(`node`, `python`, `powershell`...). Um `.cmd` precisa ser chamado via `"command": "cmd", "args": ["/c", "x.cmd"]`.
Recarregue com o comando "Reindexar apps e arquivos".
