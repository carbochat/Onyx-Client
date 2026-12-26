// Mod Browser, Impostazioni e traduzioni. Usa $, invoke, status e attempt di main.js.
const DICT = {
  en: {
    settings: "Settings", search: "Search", env_tab: "Environment", general: "General", global: "Global",
    detect: "Detect", jvm_args: "JVM arguments", game_args: "Game arguments", env: "Environment variables (KEY=VALUE)",
    pre_launch: "Pre-launch command", wrapper: "Wrapper", post_exit: "Post-exit command", lang: "Language",
    clear: "Clear cache", save: "Save", inherit: "Empty or 0: use the global or default value.",
    all: "All", problems: "Errors and warnings", errors: "Errors only", copy: "Copy", wipe: "Clear", copied: "Copied",
    force: "Download latest 1.8.9 (force)", install: "Install", saved: "Settings saved", data: "Data", java: "Java runtimes", cache: "Cache",
    ornithe: "Ornithe mods", legacy: "Legacy Fabric mods",
  },
  it: {
    copied: "Copiato", force: "Scarica ultima 1.8.9 (forza)", install: "Installa", saved: "Impostazioni salvate", data: "Dati", java: "Runtime Java", cache: "Cache",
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
const instance = () => (window.runtimeInfo?.loader ?? ($("javamode").value === "8" ? "legacy-fabric" : "ornithe"));
let runtimeRequest = 0;
async function updateRuntime() {
  const request = ++runtimeRequest;
  try {
    const info = await invoke("runtime_info", { javaMode: $("javamode").value, javaPath: $("java").value });
    if (request !== runtimeRequest) return;
    window.runtimeInfo = info;
    const name = info.loader === "legacy-fabric" ? "Legacy Fabric" : info.loader === "ornithe" ? "Ornithe" : "Fabric";
    const badge = $("runtime-badge");
    badge.textContent = info.loader_ready
      ? `1.8.9 · ${name} · Java ${info.java_major}`
      : `1.8.9 · VANILLA (nessun modloader)${info.java_major ? ` · Java ${info.java_major}` : ""}`;
    badge.classList.toggle("ready", info.loader_ready);
    if (info.warning) badge.title = info.warning;
    else badge.removeAttribute("title");
  } catch (e) {
    if (request !== runtimeRequest) return;
    window.runtimeInfo = null;
    $("runtime-badge").textContent = "1.8.9 · VANILLA (nessun modloader)";
    $("runtime-badge").classList.remove("ready");
    $("runtime-badge").title = String(e);
  }
}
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
  const info = await invoke("runtime_info", { javaMode: $("javamode").value, javaPath: $("java").value });
  if (id !== searchId) return;
  window.runtimeInfo = info;
  const target = info.loader;
  const loaderName = target === "legacy-fabric" ? "Legacy Fabric" : target === "ornithe" ? "Ornithe" : "Fabric";
  const legacyWarning = info.java_major >= 17 ? "Mod Legacy Fabric potenzialmente incompatibili con Java 17+" : "";
  const warning = [info.warning, legacyWarning].filter(Boolean).join(" · ");
  $("target").textContent = `1.8.9 · ${loaderName} · Java ${info.java_major}${warning ? ` · ⚠ ${warning}` : ""}`;
  $("runtime-badge").textContent = info.loader_ready
    ? `1.8.9 · ${loaderName} · Java ${info.java_major}`
    : `1.8.9 · VANILLA (nessun modloader) · Java ${info.java_major}`;
  $("runtime-badge").classList.toggle("ready", info.loader_ready);
  $("results").replaceChildren(row("…", ""));
  const found = await invoke("search_mods", { provider: "modrinth", instance: target, javaMajor: info.java_major, query: $("query").value });
  if (id !== searchId) return;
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
            const result = await invoke(command, { provider: "modrinth", instance: target, javaMajor: info.java_major, id: mod.id, ...extra });
            if (result.requires_force) {
              offer(result.fallback_version);
              return;
            }
            const missing = result.missing.length ? ` · mancanti: ${result.missing.join(", ")}` : "";
            status(`${mod.title}: ${result.installed.join(", ") || "✓"}${missing}`);
            control.textContent = "✓";
            await window.refreshModFiles(target);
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
$("javamode").addEventListener("change", () =>
  attempt(async () => {
    localStorage.setItem("javamode", $("javamode").value);
    settings ??= await invoke("get_settings");
    settings.global.java_mode = $("javamode").value;
    await invoke("save_settings", { settings });
    await updateRuntime();
  }),
);
$("java").addEventListener("input", () => {
  clearTimeout(window.javaRuntimeTimer);
  window.javaRuntimeTimer = setTimeout(() => attempt(updateRuntime), 350);
});
$("java").addEventListener("change", () =>
  attempt(async () => {
    settings ??= await invoke("get_settings");
    settings.global.javaw = $("java").value;
    await invoke("save_settings", { settings });
  }),
);
$("browse-play-java").addEventListener("click", () =>
  attempt(async () => {
    $("java").value = await invoke("pick_java");
    $("javamode").value = "manual";
    localStorage.setItem("javamode", "manual");
    settings ??= await invoke("get_settings");
    settings.global.javaw = $("java").value;
    settings.global.java_mode = "manual";
    await invoke("save_settings", { settings });
    await updateRuntime();
  }),
);
$("browse-settings-java").addEventListener("click", () =>
  attempt(async () => {
    $("javaw").value = await invoke("pick_java");
    $("java_mode").value = "manual";
  }),
);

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
  for (const el of fields()) {
    const value = c[el.dataset.key];
    el.value = value || (el.id === "java_mode" ? (scope ? "" : "auto") : "");
  }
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
    if (!scope) {
      const mode = settings.global.java_mode || "auto";
      $("javamode").value = mode;
      localStorage.setItem("javamode", mode);
      $("java").value = settings.global.javaw || "";
      localStorage.setItem("java", $("java").value);
    }
    await updateRuntime();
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
  if (localStorage.getItem("javamode") === null) {
    $("javamode").value = settings.global.java_mode || "auto";
    localStorage.setItem("javamode", $("javamode").value);
  }
  if (localStorage.getItem("java") === null) {
    $("java").value = settings.global.javaw || "";
    if ($("java").value) localStorage.setItem("java", $("java").value);
  }
  $("lang").value = settings.lang;
  translate();
  show();
  await updateRuntime();
});
listen("runtime-ready", ({ payload }) => {
  $("runtime-badge").textContent = payload;
  $("runtime-badge").classList.add("ready");
  $("runtime-badge").removeAttribute("title");
});
