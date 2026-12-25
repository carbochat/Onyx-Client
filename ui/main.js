const $ = (id) => document.getElementById(id);
const { invoke } = window.__TAURI__.core;

for (const id of ["nick", "ram", "java"]) {
  const saved = localStorage.getItem(id);
  if (saved !== null) $(id).value = saved;
  $(id).addEventListener("input", () => localStorage.setItem(id, $(id).value));
}
const showRam = () => ($("ramv").textContent = `${$("ram").value} GB`);
$("ram").addEventListener("input", showRam);
showRam();

const status = (text, error = false) => {
  $("status").textContent = text;
  $("status").className = error ? "err" : "";
};

$("play").addEventListener("click", async () => {
  $("play").disabled = true;
  status("Avvio in corso…");
  try {
    status(await invoke("launch_minecraft", {
      nickname: $("nick").value,
      ram: Number($("ram").value),
      javaPath: $("java").value,
    }));
  } catch (e) {
    status(String(e), true);
  } finally {
    $("play").disabled = false;
  }
});
