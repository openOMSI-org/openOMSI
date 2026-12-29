// (the app puts its trouble here: the launcher missing beside it, or ending at once)
window.serverAppFailed = text => { const t = document.getElementById("text"); t.textContent = text; t.className = "bad"; };
if ((navigator.language || "").toLowerCase().startsWith("pt")) {
  document.documentElement.lang = "pt-BR";
  document.getElementById("text").textContent = "Abrindo o painel do servidor…";
}
