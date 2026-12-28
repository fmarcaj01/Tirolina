"use strict";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let me = "";
let settings = {};
let contacts = [];
let presence = {};
let selected = null;
const transfers = new Map();
const rows = new Map();

const LIVE = ["connecting", "waiting", "asking", "active", "finishing", "reconnecting"];

/* ---------- formato ---------- */

const number = (n, digits) => n.toLocaleString(language, { maximumFractionDigits: digits });

function size(bytes) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (bytes >= 1024 && i < units.length - 1) { bytes /= 1024; i++; }
  return `${number(bytes, bytes < 10 && i > 0 ? 1 : 0)} ${units[i]}`;
}

function duration(secs) {
  if (secs < 60) return `${Math.max(1, secs)} s`;
  if (secs < 3600) return `${Math.floor(secs / 60)} min ${secs % 60 ? `${secs % 60} s` : ""}`.trim();
  return `${Math.floor(secs / 3600)} h ${Math.floor((secs % 3600) / 60)} min`;
}

function stateText(t) {
  const sending = t.direction === "send";
  const percent = t.total ? Math.floor((t.done * 100) / t.total) : 0;
  const [text, ...values] = {
    connecting: ["Buscando su equipo…"],
    waiting: ["Esperando a que acepte"],
    asking: ["Pendiente de tu respuesta"],
    active: [sending ? "Enviando {} %" : "Recibiendo {} %", percent],
    finishing: [sending ? "Terminando de guardar allí…" : "Guardando…"],
    reconnecting: ["Reconectando…"],
    done: [sending ? "Enviado y verificado" : "Recibido y verificado"],
    paused: ["En pausa al {} %", percent],
    rejected: ["Rechazado"],
    cancelled: ["Cancelado"],
    failed: ["No se ha completado"],
  }[t.state];
  return tr(text, ...values);
}

const ROUTES = { lan: "Red local", directo: "Internet, directo", relay: "Por servidor intermedio: irá lento" };

/* ---------- apariencia ---------- */

const LOOKS = {
  theme: [["atardecer", "Atardecer", "#ffb020", "#ff5e8a"], ["noche", "Noche", "#4fc3ff", "#243244"], ["selva", "Selva", "#c6f24e", "#2fe0c2"], ["neon", "Neón", "#00e5ff", "#ff3df2"], ["claro", "Claro", "#ffffff", "#d3c4ee"]],
  font: [["barlow", "Barlow"], ["outfit", "Outfit"], ["chakra", "Chakra Petch"]],
};

function renderLooks() {
  for (const [key, options] of Object.entries(LOOKS)) {
    const current = document.documentElement.dataset[key] ?? options[0][0];
    $(`${key}s`).replaceChildren(
      ...options.map(([value, label, a, b]) => {
        const button = document.createElement("button");
        button.type = "button";
        button.setAttribute("aria-pressed", value === current);
        if (a) {
          const swatch = document.createElement("i");
          swatch.className = "swatch";
          swatch.style.background = `linear-gradient(135deg, ${a}, ${b})`;
          button.append(swatch);
        }
        button.append(tr(label));
        button.onclick = () => {
          document.documentElement.dataset[key] = value;
          try { localStorage.setItem(key, value); } catch { /* solo esta sesión */ }
          renderLooks();
        };
        return button;
      }),
    );
  }
}

/* Confeti que sale del final del cable cuando algo llega. */
function celebrate(element) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const from = element.getBoundingClientRect();
  const colors = ["var(--harness)", "var(--harness-2)", "var(--ok)", "var(--text)"];
  for (let i = 0; i < 36; i++) {
    const bit = document.createElement("i");
    bit.className = "spark-bit";
    bit.style.cssText = `left:${from.right}px;top:${from.top + 8}px;background:${colors[i % colors.length]}`;
    document.body.append(bit);
    const x = -40 - Math.random() * 180 + (i % 5) * 16;
    const y = -30 - Math.random() * 110;
    bit.animate(
      [{ transform: "none", opacity: 1 }, { transform: `translate(${x * 0.7}px, ${y}px) rotate(200deg)`, opacity: 1, offset: 0.45 }, { transform: `translate(${x}px, ${y + 150}px) rotate(420deg)`, opacity: 0 }],
      { duration: 900 + Math.random() * 500, easing: "cubic-bezier(.2,.6,.5,1)" },
    ).onfinish = () => bit.remove();
  }
}

/* ---------- cronómetro y gráfica ---------- */

const seen = new Map(); // id -> cuándo llegó el último dato
const speeds = new Map(); // id -> últimas velocidades

function clock(ms) {
  const s = Math.floor(ms / 1000);
  const two = (n) => String(n).padStart(2, "0");
  return s < 3600 ? `${Math.floor(s / 60)}:${two(s % 60)}` : `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

function took(ms) {
  return ms < 60000 ? `${number(ms / 1000, 1)} s` : duration(Math.round(ms / 1000));
}

function renderClock(t) {
  const running = t.state === "active" || t.state === "finishing";
  const ms = t.elapsed_ms + (running ? performance.now() - seen.get(t.id) : 0);
  const text = t.state === "done" || ms < 1 ? "" : tr(running ? "Llevas {}" : "Transcurrido: {}", clock(ms));
  const el = rows.get(t.id).querySelector(".clock");
  if (el.textContent !== text) el.textContent = text;
}
setInterval(() => transfers.forEach(renderClock), 250);

function renderSpark(t, row) {
  let list = speeds.get(t.id) ?? [];
  if (t.state === "active") list = [...list, t.speed].slice(-48);
  speeds.set(t.id, list);
  const svg = row.querySelector(".spark");
  svg.toggleAttribute("hidden", t.state !== "active" || list.length < 3);
  const top = Math.max(...list, 1);
  svg.firstElementChild.setAttribute("points", list.map((v, i) => `${(96 * (i + 48 - list.length)) / 47},${20 - (18 * v) / top}`).join(" "));
}

/* ---------- avisos ---------- */

let toastTimer;
function toast(message) {
  $("toast").textContent = message;
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").hidden = true), 5000);
}

async function call(command, args) {
  try {
    return await invoke(command, args);
  } catch (e) {
    toast(translate(String(e)));
    throw e;
  }
}

/* ---------- contactos ---------- */

const contactOf = (id) => contacts.find((c) => c.id === id);

function renderContacts() {
  if (!contactOf(selected)) selected = contacts[0]?.id ?? null;
  const list = $("contacts");
  list.replaceChildren(
    ...contacts.map((c) => {
      const li = document.createElement("li");
      const button = document.createElement("button");
      button.dataset.peer = c.id;
      button.setAttribute("aria-current", c.id === selected);
      const avatar = document.createElement("span");
      avatar.className = "avatar";
      avatar.textContent = [...c.name][0]?.toUpperCase() ?? "?";
      avatar.style.setProperty("--hue", parseInt(c.id.slice(0, 4), 16) % 360 || 30);
      const dot = document.createElement("span");
      dot.className = presence[c.id] ? "dot on" : "dot";
      dot.title = tr(presence[c.id] ? "En línea" : "Sin conexión");
      avatar.append(dot);
      button.append(avatar, c.name);
      button.onclick = () => { selected = c.id; renderContacts(); };
      button.oncontextmenu = (e) => { e.preventDefault(); editContact(c); };
      li.append(button);
      return li;
    }),
  );
  if (!contacts.length) {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = tr("Todavía no hay nadie.");
    list.append(li);
  }
  renderTarget();
}

function renderTarget() {
  const contact = contactOf(selected);
  $("welcome").hidden = contacts.length > 0;
  $("target").hidden = !contact;
  if (!contact) return;
  $("target-name").textContent = contact.name;
  const online = presence[contact.id];
  $("target-status").textContent = tr(online ? "En línea" : online === false ? "Sin conexión" : "Comprobando…");
  $("target-status").className = online ? "status on" : "status";
}

function editContact(contact, preset) {
  const editing = Boolean(contact);
  $("contact-title").textContent = tr(editing ? "Editar contacto" : "Añadir contacto");
  $("contact-name").value = contact?.name ?? preset?.name ?? "";
  $("contact-id").value = contact?.id ?? preset?.id ?? "";
  $("contact-id").readOnly = editing;
  $("contact-auto").checked = contact?.auto_accept ?? false;
  $("contact-delete").hidden = !editing;
  $("contact-delete").textContent = tr("Borrar contacto");
  delete $("contact-delete").dataset.sure;
  $("contact-error").textContent = "";
  $("contact").showModal();
  $("contact-name").focus();
}

$("contact-save").onclick = async (e) => {
  e.preventDefault();
  const contact = {
    id: $("contact-id").value.trim(),
    name: $("contact-name").value.trim(),
    auto_accept: $("contact-auto").checked,
  };
  try {
    contacts = await invoke("save_contact", { contact });
    selected = contact.id.toLowerCase();
    $("contact").close();
    renderContacts();
  } catch (err) {
    $("contact-error").textContent = translate(String(err));
  }
};

$("contact-delete").onclick = async () => {
  const button = $("contact-delete");
  if (!button.dataset.sure) {
    button.dataset.sure = "1";
    button.textContent = tr("Pulsa otra vez para borrar");
    return;
  }
  contacts = await call("remove_contact", { id: $("contact-id").value });
  $("contact").close();
  renderContacts();
};

/* ---------- transferencias ---------- */

function createRow(t) {
  const li = document.createElement("li");
  li.className = "transfer";
  li.innerHTML = `
    <div class="top">
      <span class="title"></span><span class="size"></span>
      <svg class="spark" viewBox="0 0 96 22" aria-hidden="true" hidden><polyline/></svg>
      <span class="speed"></span><span class="eta"></span>
    </div>
    <div class="zip">
      <span class="end from"></span>
      <div class="cable">
        <svg viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">
          <path class="rope" d="M0 8 Q50 22 100 8"/><path class="ridden" d="M0 8 Q50 22 100 8"/><path class="flow" d="M0 8 Q50 22 100 8"/>
        </svg>
        <i class="post a"></i><i class="post b"></i><i class="load"></i>
      </div>
      <span class="end to"></span>
    </div>
    <div class="bottom">
      <span class="state"></span><span class="clock"></span><span class="note"></span><span class="route note"></span><span class="limit note"></span>
      <span class="buttons"></span>
    </div>`;
  return li;
}

/* Solo se rehacen los botones cuando cambian, para no perder el clic a mitad. */
function actions(t) {
  const sending = t.direction === "send";
  const list = [];
  if (LIVE.includes(t.state)) {
    if (t.state !== "asking" && t.state !== "finishing") list.push(["Pausar", "pause"]);
    if (t.state !== "finishing") list.push(["Cancelar", "cancel"]);
  } else {
    if (sending && t.state !== "done") list.push([t.state === "paused" ? "Reanudar" : "Reintentar", "resume"]);
    if (!sending && t.state === "done") list.push(["Abrir carpeta", "reveal"], ["Copiar", "copy_files"]);
    if (!sending && (t.state === "paused" || t.state === "failed")) list.push(["Descartar", "remove"]);
    else list.push(["Quitar", "remove"]);
  }
  return list;
}

function renderTransfer(t) {
  const before = transfers.get(t.id)?.state;
  seen.set(t.id, performance.now());
  transfers.set(t.id, t);
  let row = rows.get(t.id);
  if (!row) {
    row = createRow(t);
    rows.set(t.id, row);
    const older = [...rows.values()].find((r) => r !== row && Number(r.dataset.created) <= t.created);
    $("transfers").insertBefore(row, older ?? null);
  }
  const q = (s) => row.querySelector(s);
  const set = (s, value) => { if (q(s).textContent !== value) q(s).textContent = value; };

  row.dataset.state = t.state;
  row.dataset.created = t.created;
  set(".title", t.title);
  q(".title").title = t.title;
  set(".size", t.file_count > 1 ? tr("{} en {} archivos", size(t.total), number(t.file_count, 0)) : size(t.total));
  const running = t.state === "active";
  set(".speed", running && t.speed ? `${size(t.speed)}/s` : "");
  set(".eta", running && t.eta_secs != null ? duration(t.eta_secs) : "");

  // El nombre de un desconocido lo elige él: se marca para que no cuele por otro.
  const peer = contactOf(t.peer_id)?.name ?? tr("{} (sin guardar)", t.peer_name);
  set(".from", t.direction === "send" ? tr("Tú") : peer);
  set(".to", t.direction === "send" ? peer : tr("Tú"));

  const p = t.total ? t.done / t.total : t.state === "done" ? 1 : 0;
  const cable = q(".cable");
  cable.style.setProperty("--p", `${p * 100}%`);
  cable.style.setProperty("--y", `${8 + 28 * p * (1 - p)}px`);
  cable.setAttribute("role", "progressbar");
  cable.setAttribute("aria-valuenow", Math.floor(p * 100));

  set(".state", stateText(t));
  const average = t.state === "done" && t.average ? tr("en {}, a {}/s de media", took(t.elapsed_ms), size(t.average)) : "";
  set(".note", t.message ? translate(t.message) : average);
  set(".route", running && t.route ? tr(ROUTES[t.route]) : "");
  q(".route").classList.toggle("warn", t.route === "relay");
  set(".limit", running && t.limit ? tr(t.limit === "disco" ? "Frena el disco" : "Frena la red") : "");

  const wanted = actions(t);
  const key = wanted.map((a) => a[1]).join();
  const box = q(".buttons");
  if (box.dataset.key !== key) {
    box.dataset.key = key;
    box.replaceChildren(
      ...wanted.map(([label, command]) => {
        const b = document.createElement("button");
        b.className = "quiet";
        b.textContent = tr(label);
        b.onclick = async () => {
          await call(command, { id: t.id });
          if (command === "copy_files") toast(tr("Copiado. Pégalo donde quieras con Ctrl+V."));
        };
        return b;
      }),
    );
  }
  $("history").hidden = false;
  renderClock(t);
  renderSpark(t, row);
  if (t.state === "done" && before && before !== "done") celebrate(cable);
  nextOffer();
}

function removeTransfer(id) {
  transfers.delete(id);
  rows.get(id)?.remove();
  rows.delete(id);
  seen.delete(id);
  speeds.delete(id);
  $("history").hidden = rows.size === 0;
  nextOffer();
}

/* ---------- peticiones entrantes (de una en una) ---------- */

let offered = null;

function nextOffer() {
  if (offered && transfers.get(offered)?.state !== "asking") {
    offered = null;
    $("offer").close();
  }
  if (offered) return;
  const t = [...transfers.values()].filter((x) => x.state === "asking").sort((a, b) => a.created - b.created)[0];
  if (!t) return;
  offered = t.id;
  const known = contactOf(t.peer_id);
  $("offer-title").textContent = known ? tr("{} quiere enviarte", known.name) : tr("Alguien que se llama «{}» quiere enviarte", t.peer_name);
  $("offer-name").textContent = t.title;
  $("offer-size").textContent = t.file_count > 1 ? tr("{}, {} archivos", size(t.total), number(t.file_count, 0)) : size(t.total);
  $("offer-unknown").hidden = Boolean(known);
  $("offer-id").textContent = t.peer_id;
  $("offer-save").checked = false;
  $("offer-dest").textContent = tr("Se guardará en {}", settings.download_dir);
  $("offer").showModal();
  // Que un Intro suelto no acepte nada sin querer.
  $("offer-reject").focus();
}

async function answer(accept) {
  const t = transfers.get(offered);
  if (!t) return;
  const save = accept && !contactOf(t.peer_id) && $("offer-save").checked;
  await call("respond", { id: t.id, accept }).catch(() => {});
  if (save) {
    contacts = await call("save_contact", { contact: { id: t.peer_id, name: t.peer_name || tr("Sin nombre"), auto_accept: false } });
    renderContacts();
  }
}
$("offer-accept").onclick = () => answer(true);
$("offer-reject").onclick = () => answer(false);
$("offer").addEventListener("cancel", (e) => e.preventDefault());

/* ---------- enviar ---------- */

async function sendPaths(peer, paths) {
  if (!peer) return toast(tr("Primero añade un contacto."));
  toast(tr("Preparando el envío…"));
  await call("send_paths", { peer, paths });
  $("toast").hidden = true;
}

$("send-files").onclick = () => call("pick_and_send", { peer: selected, folder: false });
$("send-folder").onclick = () => call("pick_and_send", { peer: selected, folder: true });

document.addEventListener("keydown", (e) => {
  if (!(e.ctrlKey && e.key.toLowerCase() === "v")) return;
  if (document.querySelector("dialog[open]") || !selected) return;
  e.preventDefault();
  call("paste_and_send", { peer: selected });
});

/* Se puede soltar en la zona grande o directamente encima de un contacto. */
function peerUnder(position) {
  const el = document.elementFromPoint(position.x / devicePixelRatio, position.y / devicePixelRatio);
  return el?.closest("[data-peer]") ?? null;
}

function setupDrop() {
  window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
    document.querySelectorAll("#contacts .over").forEach((b) => b.classList.remove("over"));
    if (payload.type === "leave") return document.body.classList.remove("dragging");
    const over = payload.position && peerUnder(payload.position);
    over?.classList.add("over");
    document.body.classList.toggle("dragging", payload.type !== "drop" && !over);
    if (payload.type === "drop" && payload.paths.length && !document.querySelector("dialog[open]")) {
      sendPaths(over?.dataset.peer ?? selected, payload.paths);
    }
  });
}

/* ---------- ajustes e ID ---------- */

async function copyId() {
  await call("copy_text", { value: me });
  toast(tr("ID copiado. Pásaselo a la otra persona."));
}
$("copy-id").onclick = copyId;
$("welcome-copy").onclick = copyId;
$("add-contact").onclick = () => editContact(null);
$("welcome-add").onclick = () => editContact(null);
$("edit-contact").onclick = () => editContact(contactOf(selected));

document.querySelectorAll("[data-close]").forEach((b) => (b.onclick = () => b.closest("dialog").close()));

$("open-settings").onclick = () => {
  $("set-name").value = settings.name;
  $("set-dir").value = settings.download_dir;
  $("set-contacts").checked = settings.contacts_only;
  $("set-lan").checked = settings.lan_only;
  $("set-error").textContent = "";
  $("set-menu").checked = settings.context_menu;
  $("set-autostart").checked = settings.autostart;
  $("set-language").replaceChildren(...LANGUAGES.map(([code, name]) => new Option(name, code, false, code === language)));
  renderLooks();
  $("settings").showModal();
};
$("set-pick").onclick = async () => {
  const dir = await call("pick_download_dir");
  if (dir) $("set-dir").value = dir;
};
$("set-save").onclick = async (e) => {
  e.preventDefault();
  const next = {
    name: $("set-name").value.trim(),
    download_dir: $("set-dir").value,
    contacts_only: $("set-contacts").checked,
    lan_only: $("set-lan").checked,
    language: $("set-language").value,
    context_menu: $("set-menu").checked,
    autostart: $("set-autostart").checked,
  };
  const needsRestart = next.lan_only !== settings.lan_only;
  try {
    await invoke("save_settings", { settings: next });
  } catch (err) {
    $("set-error").textContent = translate(String(err));
    return;
  }
  const relabel = next.language !== settings.language;
  settings = next;
  $("my-name").textContent = settings.name;
  $("settings").close();
  if (needsRestart) await call("restart");
  // Recargar es lo más simple para volver a pintar todo en el idioma nuevo.
  else if (relabel) location.reload();
};

/* ---------- actualizaciones ---------- */

async function installUpdate() {
  $("update-now").disabled = true;
  $("update-text").textContent = tr("Actualizando. Tirolina se volverá a abrir sola.");
  try {
    await invoke("update_install");
  } catch (e) {
    toast(translate(String(e)));
  }
  $("update-now").disabled = false;
}
$("update-now").onclick = installUpdate;

/* Al abrir se instala sola; con la app ya en uso, solo avisa. */
async function checkUpdate(atStart) {
  let version;
  try {
    version = await invoke("update_check");
  } catch {
    return; // sin internet o todavía sin releases
  }
  if (!version) return;
  $("update-text").textContent = tr("Hay una versión nueva: {}.", version);
  $("update").hidden = false;
  const busy = [...transfers.values()].some((t) => LIVE.includes(t.state));
  if (atStart && !busy && !document.querySelector("dialog[open]")) installUpdate();
}

/* ---------- «Enviar con Tirolina» ---------- */

let pending = [];

async function askWhom() {
  pending.push(...(await invoke("take_pending")));
  if (!pending.length || $("offer").open) return;
  if (!contacts.length) {
    pending = [];
    return toast(tr("Primero añade un contacto."));
  }
  $("sendto-what").textContent = pending.map((p) => p.split(/[\\/]/).pop()).join(", ");
  $("sendto-list").replaceChildren(
    ...contacts.map((c) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = c.name;
      button.onclick = () => {
        const paths = pending;
        $("sendto").close();
        selected = c.id;
        renderContacts();
        sendPaths(c.id, paths);
      };
      return button;
    }),
  );
  if (!$("sendto").open) $("sendto").showModal();
}
$("sendto").addEventListener("close", () => (pending = []));
// Si había una petición delante, se pregunta al cerrarla.
$("offer").addEventListener("close", askWhom);

/* ---------- arranque ---------- */

async function start() {
  // Primero se escucha y luego se pide la foto, para no perder ningún aviso.
  const early = [];
  let ready = false;
  const apply = (event) => {
    if (event.type === "transfer") renderTransfer(event.transfer);
    else if (event.type === "removed") removeTransfer(event.id);
    else if (event.type === "presence") {
      presence[event.id] = event.online;
      renderContacts();
    }
  };
  await window.__TAURI__.event.listen("engine", ({ payload }) => (ready ? apply(payload) : early.push(payload)));

  const snapshot = await invoke("init");
  me = snapshot.id;
  settings = snapshot.settings;
  contacts = snapshot.contacts;
  presence = snapshot.presence;
  setLanguage(settings.language);
  translatePage();
  // La primera vez se guarda el idioma del sistema, que también usan bandeja y avisos.
  if (!settings.language) {
    settings = { ...settings, language };
    call("save_settings", { settings }).catch(() => {});
  }
  $("my-name").textContent = settings.name;
  $("my-id").textContent = me;
  $("welcome-id").textContent = me;
  $("version").textContent = `Tirolina ${snapshot.version}`;
  renderContacts();
  snapshot.transfers.forEach(renderTransfer);
  ready = true;
  early.forEach(apply);
  setupDrop();
  await window.__TAURI__.event.listen("pending", askWhom);
  askWhom();
  if (!settings.lan_only) {
    checkUpdate(true);
    setInterval(() => checkUpdate(false), 30 * 60 * 1000);
  }
}

start();
