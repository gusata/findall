// Plugin de exemplo: recebe a busca em process.argv[2] e imprime um JSON de itens.
const query = process.argv[2] || "";
const count = Math.min(Math.max(parseInt(query, 10) || 1, 1), 10);

const items = Array.from({ length: count }, () => {
  const id = crypto.randomUUID();
  return { title: id, subtitle: "Enter cola · Shift+Enter só copia", action: { type: "paste", value: id } };
});

console.log(JSON.stringify(items));
