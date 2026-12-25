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
  $("play").disabled = $("login").disabled = v;
};

for (const id of ["nick", "ram", "java", "javamode"]) {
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
$("login").addEventListener("click", () =>
  attempt(async () => {
    setBusy(true);
    try {
      if (await invoke("account")) {
        await invoke("ms_logout");
        status("Disconnesso");
      } else {
        status("Richiedo il codice…");
        status(`Accesso effettuato: ${await invoke("ms_login")}`);
      }
    } finally {
      $("code").hidden = true;
      setBusy(false);
      await showAccount();
    }
  }),
);
listen("device-code", ({ payload: [code, url] }) => {
  const strong = document.createElement("b");
  strong.textContent = code;
  $("code").replaceChildren(`Apri ${url} e inserisci il codice`, strong);
  $("code").hidden = false;
  status("In attesa della conferma nel browser…");
});
listen("status", ({ payload }) => status(payload));

// Con Java 8 la tab Mod mostra le mod Legacy Fabric.
const filesKind = () => (tab === "mods" && $("javamode").value === "8" ? "legacy" : tab);

async function refresh() {
  if (tab === "play") return;
  const kind = filesKind();
  const files = await invoke("list_files", { kind });
  if (kind !== filesKind()) return;
  $("list").replaceChildren(
    ...files.map(({ name, enabled }) => {
      const li = document.createElement("li");
      li.className = enabled ? "" : "off";
      const box = document.createElement("input");
      box.type = "checkbox";
      box.checked = enabled;
      box.ariaLabel = `Attiva ${name}`;
      box.onchange = () =>
        attempt(async () => {
          try {
            await invoke("toggle_file", { kind, name, enabled: box.checked });
          } finally {
            await refresh();
          }
        });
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
    $("files-view").hidden = tab === "play";
    $("hint").textContent = `Trascina qui i file ${tab === "mods" ? ".jar" : ".zip"}`;
    $("list").replaceChildren();
    attempt(refresh);
  }),
);

const added = async (count) => {
  if (count) status(`File aggiunti: ${count}`);
  await refresh();
};
$("add").addEventListener("click", () => attempt(async () => added(await invoke("pick_files", { kind: filesKind() }))));
listen("tauri://drag-enter", () => document.body.classList.add("drag"));
listen("tauri://drag-leave", () => document.body.classList.remove("drag"));
listen("tauri://drag-drop", ({ payload }) => {
  document.body.classList.remove("drag");
  if (tab !== "play") attempt(async () => added(await invoke("add_files", { kind: filesKind(), paths: payload.paths })));
});

async function play(forceOffline = false) {
  if (busy) return;
  setBusy(true);
  $("alert").hidden = true;
  status("Preparazione…");
  try {
    status(await invoke("launch_minecraft", {
      online: !forceOffline && online(),
      nickname: $("nick").value,
      ram: Number($("ram").value),
      javaPath: $("java").value,
      javaMode: $("javamode").value,
    }));
  } catch (e) {
    const text = String(e);
    if (text.startsWith("AUTH:")) {
      $("alert-text").textContent = `Accesso Microsoft non riuscito: ${text.slice(5)}`;
      $("alert").hidden = false;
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
