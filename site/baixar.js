// Mostra só os arquivos que a versão mais recente tem de verdade.
"use strict";
const API = "https://api.github.com/repos/FreezaMotoqueiro/RustClipper/releases/latest";
const PAGE = "https://github.com/FreezaMotoqueiro/RustClipper/releases/";
const FILES = [
  { file: "RustClipper-Setup.exe", system: "windows", main: true, title: "Windows", note: "Windows 10 e 11" },
  { file: "RustClipper-x86_64.AppImage", system: "linux", main: true, title: "Linux", note: "AppImage" },
  { file: "rustclipper-x86_64.pkg.tar.zst", system: "arch", main: true, title: "CachyOS e Arch", note: "Pacote .pkg.tar.zst" },
  { file: "rustclipper_amd64.deb", title: "Ubuntu 24.04 e Debian 13 (.deb)" },
  { file: "rustclipper-x86_64.rpm", title: "Fedora (.rpm)" },
  { file: "RustClipper-Windows-Portable.zip", title: "Windows portátil, sem instalar (.zip)" },
];

function detected() {
  const agent = navigator.userAgent;
  if (/Android|iPhone|iPad/.test(agent)) return null;
  if (/Windows/.test(agent)) return "windows";
  return /Linux/.test(agent) ? "linux" : null;
}

function element(tag, text, properties = {}) {
  const e = document.createElement(tag);
  e.textContent = text;
  return Object.assign(e, properties);
}

function show(release) {
  const status = document.getElementById("versao");
  const assets = new Map(release.assets.map((a) => [a.name, a]));
  const available = FILES.filter((f) => assets.has(f.file));
  if (available.length === 0) {
    status.textContent = "Ainda não há instaladores na versão mais recente. Veja a lista de versões abaixo.";
    return;
  }
  const date = new Date(release.published_at).toLocaleDateString("pt-BR");
  status.textContent = `Versão ${release.tag_name.replace(/^v/, "")}, de ${date}.`;
  const system = detected();
  available.sort((a, b) => (b.system === system) - (a.system === system));
  for (const f of available) {
    const megabytes = `${Math.round(assets.get(f.file).size / 1e6)} MB`;
    const href = `${PAGE}latest/download/${f.file}`;
    if (f.main) {
      const suggested = system && f.system === system;
      const link = element("a", f.title, { href, className: suggested ? "botao sugerido" : "botao" });
      link.append(element("small", `${f.note}, ${megabytes}${suggested ? ". Parece ser o seu" : ""}`));
      document.getElementById("principais").append(link);
    } else {
      const item = element("li", "");
      item.append(element("a", f.title, { href }), `, ${megabytes}`);
      document.getElementById("outras").append(item);
    }
  }
  document.getElementById("opcoes").hidden = false;
}

fetch(API, { headers: { Accept: "application/vnd.github+json" } })
  .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
  .then(show)
  .catch(() => {
    document.getElementById("versao").textContent =
      "Não foi possível consultar a versão mais recente agora. Use a lista de versões abaixo.";
  });
