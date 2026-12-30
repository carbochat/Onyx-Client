const $ = (id) => document.getElementById(id);
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
let tab = "play";
let busy = false;

const status = (text, error = false) => {
  $("status").textContent = text;
  $("status").className = error ? "err" : "";
};
const attempt = async (fn) => {
  try {
    await fn();
  } catch (e) {
    status(String(e), true);
  }
};
const setBusy = (v) => {
  busy = v;
  $("play").disabled = $("login").disabled = $("instance").disabled = $("clone").disabled = v;
};

for (const id of ["nick", "ram"]) {
  const saved = localStorage.getItem(id);
  if (saved !== null) $(id).value = saved;
  $(id).addEventListener("input", () => localStorage.setItem(id, $(id).value));
}
const showRam = () => ($("ramv").textContent = `${$("ram").value} GB`);
$("ram").addEventListener("input", showRam);
showRam();

const online = () => document.querySelector("[name=mode]:checked").value === "microsoft";
const showMode = () => {
  $("offline").hidden = online();
  $("microsoft").hidden = !online();
  localStorage.setItem("mode", online() ? "microsoft" : "offline");
};
if (localStorage.getItem("mode") === "microsoft") document.querySelector("[value=microsoft]").checked = true;
document.querySelectorAll("[name=mode]").forEach((r) => r.addEventListener("change", showMode));
showMode();

const showAccount = async () => {
  const name = await invoke("account");
  $("who").textContent = name ?? "Nessun account";
  $("login").textContent = name ? "Esci" : "Accedi";
};
async function login() {
  if (busy) return;
  setBusy(true);
  $("setup").hidden = true;
  status("Apro la pagina di accesso Microsoft…");
  try {
    status(`Accesso effettuato: ${await invoke("ms_login")}`);
  } catch (e) {
    if (String(e) === "SETUP") {
      $("setup").hidden = false;
      drawer(true);
      status("Accesso Microsoft non ancora attivato in questa build");
    } else {
      status(String(e), true);
    }
  } finally {
    $("code").hidden = true;
    setBusy(false);
    await showAccount();
  }
}
$("login").addEventListener("click", () =>
  attempt(async () => {
    if (await invoke("account")) {
      await invoke("ms_logout");
      status("Disconnesso");
      await showAccount();
    } else {
      await login();
    }
  }),
);
// Scegliendo Microsoft senza account parte subito l'accesso.
document.querySelector("[value=microsoft]").addEventListener("change", () =>
  attempt(async () => {
    if (!(await invoke("account"))) await login();
  }),
);
$("portal").addEventListener("click", () => attempt(() => invoke("ms_portal")));
$("savecid").addEventListener("click", () =>
  attempt(async () => {
    await invoke("ms_setup", { clientId: $("clientid").value });
    await login();
  }),
);
listen("device-code", ({ payload: [code, url] }) => {
  const strong = document.createElement("b");
  strong.textContent = code;
  $("code").replaceChildren(`Browser aperto su ${url}. Il codice è già copiato: se richiesto, incollalo`, strong);
  $("code").hidden = false;
  drawer(true);
  status("In attesa della conferma nel browser…");
});
listen("status", ({ payload }) => status(payload));

// Con Java 8 la tab Mod mostra le mod Legacy Fabric.
async function refresh() {
  if (tab !== "mods" && tab !== "packs") return;
  const kind = tab;
  const files = await invoke("list_files", { kind });
  if (kind !== tab) return;
  $("list").replaceChildren(
    ...files.map(({ name, enabled }) => {
      const li = document.createElement("li");
      li.className = enabled ? "" : "off";
      const box = document.createElement("input");
      box.type = "checkbox";
      box.checked = enabled;
      box.ariaLabel = `Attiva ${name}`;
      box.onchange = () => {
        const wanted = box.checked;
        // La spunta cambia solo quando il file è stato davvero rinominato.
        box.checked = !wanted;
        box.disabled = true;
        attempt(async () => {
          try {
            await invoke("toggle_file", { kind, name, enabled: wanted });
          } finally {
            await refresh();
          }
        });
      };
      const label = document.createElement("span");
      label.textContent = name.replace(/\.disabled$/, "");
      const del = document.createElement("button");
      del.textContent = "Elimina";
      // Doppio clic di conferma.
      del.onclick = () => {
        if (!del.classList.contains("confirm")) {
          del.classList.add("confirm");
          del.textContent = "Confermi?";
          setTimeout(() => {
            del.classList.remove("confirm");
            del.textContent = "Elimina";
          }, 3000);
          return;
        }
        attempt(async () => {
          await invoke("delete_file", { kind, name });
          await refresh();
        });
      };
      li.append(box, label, del);
      return li;
    }),
  );
}

document.querySelectorAll("[data-tab]").forEach((b) =>
  b.addEventListener("click", () => {
    tab = b.dataset.tab;
    document.querySelectorAll("[data-tab]").forEach((o) => o.setAttribute("aria-selected", o === b));
    $("play-view").hidden = tab !== "play";
    $("files-view").hidden = tab !== "mods" && tab !== "packs";
    $("browse-view").hidden = tab !== "browse";
    $("settings-view").hidden = tab !== "settings";
    $("console-view").hidden = tab !== "console";
    document.dispatchEvent(new CustomEvent("tab", { detail: tab }));
    $("hint").textContent = `Trascina qui i file ${tab === "mods" ? ".jar" : ".zip"}`;
    $("list").replaceChildren();
    attempt(refresh);
  }),
);

const added = async (count) => {
  if (count) status(`File aggiunti: ${count}`);
  await refresh();
};
$("add").addEventListener("click", () => attempt(async () => added(await invoke("pick_files", { kind: tab }))));
listen("tauri://drag-enter", () => document.body.classList.add("drag"));
listen("tauri://drag-leave", () => document.body.classList.remove("drag"));
listen("tauri://drag-drop", ({ payload }) => {
  document.body.classList.remove("drag");
  if (tab === "mods" || tab === "packs") attempt(async () => added(await invoke("add_files", { kind: tab, paths: payload.paths })));
});

async function play(forceOffline = false) {
  if (busy) return;
  setBusy(true);
  $("alert").hidden = true;
  $("diagnostics").replaceChildren();
  $("diagnostics").hidden = true;
  status("Preparazione…");
  try {
    status(await invoke("launch_minecraft", {
      online: !forceOffline && online(),
      nickname: $("nick").value,
      ram: Number($("ram").value),
      gui: $("gui").checked,
      boost: $("boost").checked,
    }));
  } catch (e) {
    const text = String(e);
    if (text.startsWith("AUTH:")) {
      $("setup").hidden = text !== "AUTH:SETUP";
      $("alert-text").textContent = `Accesso Microsoft non riuscito: ${text === "AUTH:SETUP" ? "da attivare" : text.slice(5)}`;
      $("alert").hidden = false;
      drawer(true);
      status("Scegli come continuare");
    } else {
      status(text, true);
    }
  } finally {
    setBusy(false);
    attempt(refresh);
  }
}
$("play").addEventListener("click", () => play());
$("go-offline").addEventListener("click", () => play(true));
$("retry").addEventListener("click", () => play());

attempt(showAccount);
window.__TAURI__.app.getVersion().then((v) => ($("version").textContent = `v${v}`));
// --- Diagnostica ---
listen("progress", ({ payload }) => {
  $("track").hidden = payload === null;
  $("bar").style.width = `${payload ?? 0}%`;
});
listen("diagnostic", ({ payload: { instance, java, cause, action: advice, detail, file, disabled } }) => {
  const box = document.createElement("div");
  box.className = "diag";
  const text = document.createElement("div");
  const title = document.createElement("b");
  const info = document.createElement("small");
  title.textContent = file ? `${file}${disabled ? " · disattivata" : ""}` : "Problema rilevato";
  info.textContent = `${instance} · Java ${java} · ${detail}`;
  text.append(title, ` — ${cause} → ${advice}`, info);
  box.append(text);
  const action = (label, run) => {
    const button = document.createElement("button");
    button.className = "small";
    button.textContent = label;
    button.onclick = () =>
      attempt(async () => {
        if ((await run()) !== false) button.disabled = true;
      });
    box.append(button);
  };
  if (file) {
    action(disabled ? "Riattiva" : "Disabilita", async () => {
      await invoke("toggle_file", { kind: "mods", name: file, enabled: disabled });
      status(`${file}: ${disabled ? "riattivata" : "disattivata"}`);
      await refresh();
    });
  }
  action("Riprova / Ripara", () => {
    if (busy) return false;
    play();
  });
  $("diagnostics").append(box);
  $("diagnostics").hidden = false;
});

// --- Istanze e rete ---
async function loadInstances() {
  const { active, list } = await invoke("list_instances");
  $("instance").replaceChildren(...list.map((i) => new Option(i.id, i.id, false, i.id === active)));
  const current = list.find((i) => i.id === active);
  $("stack").textContent = `Onyx · ${current.nome}`;
  $("cards").replaceChildren(
    ...list.map((i) => {
      const card = document.createElement("button");
      card.className = `instance ${i.loader === "forge" ? "forge" : ""}`;
      card.setAttribute("aria-pressed", i.id === active);
      const title = document.createElement("strong");
      title.textContent = i.loader === "forge" ? "Forge 1.8.9" : "1.8.9 PvP";
      const info = document.createElement("small");
      info.textContent = `${i.id} · Java ${i.java_version}`;
      card.append(title, info);
      card.onclick = () =>
        attempt(async () => {
          if (busy) return;
          await invoke("select_instance", { id: i.id });
          await loadInstances();
        });
      return card;
    }),
  );
  $("diagnostics").replaceChildren();
  $("diagnostics").hidden = true;
  $("netresult").textContent = "";
  $("results").replaceChildren();
  $("installed").textContent = "";
  await refresh();
}
$("clone").addEventListener("click", () =>
  attempt(async () => {
    setBusy(true);
    try {
      status(`Creata ${await invoke("clone_instance", { forge: $("clone-java").value === "forge" })}`);
      await loadInstances();
    } finally {
      setBusy(false);
    }
  }),
);
$("netcheck").addEventListener("click", () =>
  attempt(async () => {
    $("netcheck").disabled = true;
    $("netresult").textContent = "Controllo…";
    try {
      $("netresult").textContent = await invoke("net_check");
    } catch (e) {
      $("netresult").textContent = String(e);
    } finally {
      $("netcheck").disabled = false;
    }
  }),
);
$("open").addEventListener("click", () => attempt(() => invoke("open_folder", { kind: tab })));
attempt(loadInstances);
$("gui").checked = localStorage.getItem("gui") !== "off";
$("gui").addEventListener("change", () => localStorage.setItem("gui", $("gui").checked ? "on" : "off"));
// --- Pannello opzioni ---
const drawer = (show) => {
  $("drawer").hidden = !show;
  $("options-toggle").setAttribute("aria-expanded", show);
};
$("options-toggle").addEventListener("click", () => drawer($("drawer").hidden));
$("account-chip").addEventListener("click", () => {
  document.querySelector('[data-tab="play"]').click();
  drawer(true);
});
const chip = async () => {
  $("chip-name").textContent = online() ? ((await invoke("account")) ?? "Accedi") : $("nick").value || "Offline";
};
$("nick").addEventListener("input", () => attempt(chip));
document.querySelectorAll("[name=mode]").forEach((r) => r.addEventListener("change", () => attempt(chip)));
attempt(chip);
document.body.classList.add("home-tab");
document.addEventListener("tab", ({ detail }) => document.body.classList.toggle("home-tab", detail === "play"));

$("boost").checked = localStorage.getItem("boost") !== "off";
$("boost").addEventListener("change", () => localStorage.setItem("boost", $("boost").checked ? "on" : "off"));
$("maxfps").addEventListener("click", () =>
  attempt(async () => {
    await invoke("max_fps");
    status("Grafica impostata per i massimi FPS (copia in options.backup.txt). Vale dal prossimo avvio.");
  }),
);
