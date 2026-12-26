// Mod Browser, Impostazioni e traduzioni. Usa $, invoke, status e attempt di main.js.
const DICT = {
  en: {
    play: "Home", mods: "Mods", packs: "Textures", copy_report: "Copy report", send_report: "Send diagnostics", report_copied: "Report copied",
    settings: "Settings", search: "Search", env_tab: "Environment", general: "General", global: "Global",
    detect: "Detect", jvm_args: "JVM arguments", game_args: "Game arguments", env: "Environment variables (KEY=VALUE)",
    pre_launch: "Pre-launch command", wrapper: "Wrapper", post_exit: "Post-exit command", lang: "Language",
    clear: "Clear cache", save: "Save", inherit: "Empty or 0: use the global or default value.",
    all: "All", problems: "Errors and warnings", errors: "Errors only", copy: "Copy", wipe: "Clear", copied: "Copied",
    force: "Download latest 1.8.9 (force)", install: "Install", saved: "Settings saved", data: "Data", java: "Java runtime", cache: "Cache", mods: "Mods",
  },
  it: {
    report_copied: "Report copiato",
    copied: "Copiato", force: "Scarica ultima 1.8.9 (forza)", install: "Installa", saved: "Impostazioni salvate", data: "Dati", java: "Runtime Java", cache: "Cache", mods: "Mod",
  },
};
let settings = null;
const tr = (key) => DICT[settings?.lang ?? "it"]?.[key] ?? key;
const translate = () => {
  document.documentElement.lang = settings.lang;
  for (const el of document.querySelectorAll("[data-i18n]")) {
    el.dataset.it ??= el.textContent;
    el.textContent = DICT[settings.lang]?.[el.dataset.i18n] ?? el.dataset.it;
  }
};
const showInstalled = async () => {
  const files = await invoke("list_files", { kind: "mods" });
  $("installed").textContent = `Installate (${files.length}): ${files.map((f) => `${f.name}${f.enabled ? "" : " (off)"}`).join(", ") || "—"}`;
};
const row = (title, detail) => {
  const li = document.createElement("li");
  const span = document.createElement("span");
  const small = document.createElement("small");
  span.textContent = title;
  small.textContent = detail;
  span.append(small);
  li.append(span);
  return li;
};

// --- Mod Browser ---
let searchId = 0;
async function search() {
  const id = ++searchId;
  await showInstalled();
  $("results").replaceChildren(row("…", ""));
  const found = await invoke("search_mods", { provider: "modrinth", query: $("query").value });
  if (id !== searchId) return;
  // Prima le mod che dichiarano il loader attivo.
  found.sort((a, b) => a.check_loader - b.check_loader);
  $("results").replaceChildren(
    ...found.map((mod) => {
      const li = row(`${mod.title} · ${mod.author}${mod.check_loader ? " · ⚠ Verifica loader" : ""}`, `${mod.description} (${mod.downloads.toLocaleString()} download)`);
      const button = document.createElement("button");
      button.textContent = tr("install");
      // Esegue l'installazione e aggiorna subito la lista mod.
      const run = (control, command, extra) =>
        attempt(async () => {
          control.disabled = true;
          try {
            const result = await invoke(command, { provider: "modrinth", id: mod.id, ...extra });
            if (result.requires_force) {
              offer(result.fallback_version);
              return;
            }
            const missing = result.missing.length ? ` · mancanti: ${result.missing.join(", ")}` : "";
            status(`${mod.title}: ${result.installed.join(", ") || "✓"}${missing}`);
            control.textContent = "✓";
            await showInstalled();
            await refresh();
          } catch (e) {
            control.disabled = false;
            throw e;
          }
        });
      const offer = (version) => {
        const force = document.createElement("button");
        const latest = version.game_versions.includes("1.8.9");
        // Se non esiste nessuna build 1.8.9 lo dice sul pulsante.
        force.textContent = latest ? tr("force") : `${tr("force").replace("1.8.9", version.game_versions.at(-1) ?? "?")}`;
        force.title = `${version.number} · ${version.loaders.join(", ")}`;
        force.onclick = () => run(force, "force_install_mod", { versionId: version.version_id });
        status(`${mod.title}: ⚠ ${version.loaders.join(", ")} ${version.number}`);
        button.replaceWith(force);
      };
      button.onclick = () => run(button, "install_mod", {});
      li.append(button);
      return li;
    }),
  );
}
$("search").addEventListener("click", () => attempt(search));
$("query").addEventListener("keydown", (e) => e.key === "Enter" && attempt(search));

// --- Impostazioni ---
const config = () => settings.global;
const fields = () => document.querySelectorAll("[data-key]");
const read = () => {
  const c = config();
  for (const el of fields()) c[el.dataset.key] = el.type === "number" ? Math.max(0, Math.floor(Number(el.value)) || 0) : el.value;
};
const show = () => {
  const c = config();
  for (const el of fields()) el.value = c[el.dataset.key] || "";
};
async function storage() {
  const { rows, cache } = await invoke("storage_info");
  const mb = (bytes) => `${(bytes / 1048576).toFixed(1)} MB`;
  $("storage").replaceChildren(
    ...rows.map((r) => row(`${tr(r.name)} · ${mb(r.bytes)}`, r.path)),
    row(`${tr("cache")} · ${mb(cache)}`, ""),
  );
}
$("lang").addEventListener("change", () => {
  settings.lang = $("lang").value;
  translate();
  attempt(storage);
});
$("save").addEventListener("click", () =>
  attempt(async () => {
    read();
    await invoke("save_settings", { settings });
    status(tr("saved"));
  }),
);
$("clear").addEventListener("click", () =>
  attempt(async () => {
    await invoke("clear_cache");
    await storage();
  }),
);
document.querySelectorAll("[data-sub]").forEach((button) =>
  button.addEventListener("click", () => {
    document.querySelectorAll("[data-sub]").forEach((b) => b.classList.toggle("on", b === button));
    document.querySelectorAll("[data-page]").forEach((p) => (p.hidden = p.dataset.page !== button.dataset.sub));
  }),
);
// --- Report ---
const copyReport = async () => {
  await navigator.clipboard.writeText(await invoke("diagnostic_report"));
  status(tr("report_copied"));
};
$("copy-report").addEventListener("click", () => attempt(copyReport));
$("copy-report2").addEventListener("click", () => attempt(copyReport));
$("send-report").addEventListener("click", () =>
  attempt(async () => {
    await copyReport();
    await invoke("mail_report");
  }),
);

// --- Console ---
let logText = "";
let shownLog = null;
let timer = null;
const paintLog = () => {
  const level = $("level").value;
  const wanted = level === "errors" ? /ERRORE|\[panic\]/ : level === "problems" ? /ERRORE|AVVISO|\[panic\]/ : null;
  const text = wanted ? logText.split("\n").filter((l) => wanted.test(l)).join("\n") : logText;
  // Ridisegna solo se cambia, per non perdere la selezione.
  if (text === shownLog) return;
  const box = $("log");
  const bottom = box.scrollHeight - box.scrollTop - box.clientHeight < 30;
  box.textContent = shownLog = text;
  if (bottom) box.scrollTop = box.scrollHeight;
};
const loadLog = async () => {
  logText = await invoke("read_log");
  paintLog();
};
$("level").addEventListener("change", paintLog);
$("copy").addEventListener("click", () =>
  attempt(async () => {
    await navigator.clipboard.writeText($("log").textContent);
    status(tr("copied"));
  }),
);
$("wipe").addEventListener("click", () =>
  attempt(async () => {
    await invoke("clear_log");
    await loadLog();
  }),
);

document.addEventListener("tab", ({ detail }) => {
  clearInterval(timer);
  if (detail === "console") {
    attempt(loadLog);
    timer = setInterval(() => attempt(loadLog), 2000);
  }
  if (detail === "browse") attempt(search);
  if (detail === "settings") attempt(storage);
});
attempt(async () => {
  settings = await invoke("get_settings");
  $("lang").value = settings.lang;
  translate();
  show();
});
