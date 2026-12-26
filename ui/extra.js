// Mod Browser, Impostazioni e traduzioni. Usa $, invoke, status e attempt di main.js.
const DICT = {
  en: {
    settings: "Settings", search: "Search", env_tab: "Environment", general: "General", global: "Global",
    detect: "Detect", jvm_args: "JVM arguments", game_args: "Game arguments", env: "Environment variables (KEY=VALUE)",
    pre_launch: "Pre-launch command", wrapper: "Wrapper", post_exit: "Post-exit command", lang: "Language",
    clear: "Clear cache", save: "Save", inherit: "Empty or 0: use the global or default value.",
    install: "Install", saved: "Settings saved", data: "Data", java: "Java runtimes", cache: "Cache",
    ornithe: "Ornithe mods", legacy: "Legacy Fabric mods",
  },
  it: {
    install: "Installa", saved: "Impostazioni salvate", data: "Dati", java: "Runtime Java", cache: "Cache",
    ornithe: "Mod Ornithe", legacy: "Mod Legacy Fabric",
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
const instance = () => ($("javamode").value === "8" ? "legacy" : "ornithe");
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
  const target = instance();
  $("target").textContent = `1.8.9 · ${target === "legacy" ? "Legacy Fabric" : "Ornithe"}`;
  $("results").replaceChildren(row("…", ""));
  const found = await invoke("search_mods", { provider: "modrinth", instance: target, query: $("query").value });
  if (id !== searchId) return;
  $("results").replaceChildren(
    ...found.map((mod) => {
      const li = row(`${mod.title} · ${mod.author}${mod.check_loader ? " · ⚠ Verifica loader" : ""}`, `${mod.description} (${mod.downloads.toLocaleString()} download)`);
      const button = document.createElement("button");
      button.textContent = tr("install");
      button.onclick = () =>
        attempt(async () => {
          button.disabled = true;
          try {
            const files = await invoke("install_mod", { provider: "modrinth", instance: target, id: mod.id });
            status(files.length ? `+ ${files.join(", ")}` : `${mod.title}: ✓`);
            button.textContent = "✓";
            await refresh();
          } catch (e) {
            button.disabled = false;
            throw e;
          }
        });
      li.append(button);
      return li;
    }),
  );
}
$("search").addEventListener("click", () => attempt(search));
$("query").addEventListener("keydown", (e) => e.key === "Enter" && attempt(search));

// --- Impostazioni ---
let scope = "";
const config = () => (scope ? (settings.instances[scope] ??= {}) : settings.global);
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
$("scope").addEventListener("change", () => {
  read();
  scope = $("scope").value;
  show();
});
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
$("detect").addEventListener("click", () =>
  attempt(async () => {
    $("javaw").value = await invoke("detect_java", { instance: scope || instance() });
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
document.addEventListener("tab", ({ detail }) => {
  if (detail === "browse") attempt(search);
  if (detail === "settings") attempt(storage);
});
attempt(async () => {
  settings = await invoke("get_settings");
  $("lang").value = settings.lang;
  translate();
  show();
});
