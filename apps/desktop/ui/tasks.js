// Tâches communes : liste, ajout, modification, case à cocher.
// Les rappels (notifications) sont gérés côté Rust (src-tauri/src/reminders.rs).

(() => {
  const tauri = window.__TAURI__;
  if (!tauri?.core?.invoke) return;
  const { invoke } = tauri.core;
  const $ = (id) => document.getElementById(id);
  const form = $("task-form");
  const titleInput = $("task-title");
  const assigneeSelect = $("task-assignee");
  const dueInput = $("task-due");
  const durationInput = $("task-duration");
  const groupInput = $("task-group");
  const groupOptions = $("task-groups");
  const repeatSelect = $("task-repeat");
  const daysBox = $("task-days");
  const dayChecks = [...daysBox.querySelectorAll("input[type=checkbox]")];
  const saveButton = $("task-save");
  const cancelButton = $("task-cancel");
  const errorBox = $("task-error");
  const list = $("tasks");

  let editingId = null;
  // Tâches qui viennent d'être cochées ici : animées au prochain affichage.
  const justChecked = new Set();

  function showError(message) {
    errorBox.textContent = message ?? "";
    errorBox.hidden = !message;
  }

  // Prénom choisi en haut de l'écran (« Je suis »).
  const me = () => $("author").value;

  function formatDate(ms) {
    return new Date(ms).toLocaleString("fr-FR", { dateStyle: "short", timeStyle: "short" });
  }

  // <input type="datetime-local"> travaille en heure locale, sans fuseau.
  function toInputValue(ms) {
    const d = new Date(ms);
    const pad = (n) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function fromInputValue(value) {
    if (!value) return null;
    const ms = new Date(value).getTime();
    return Number.isFinite(ms) ? ms : null;
  }

  const DAY_NAMES = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

  // Valeur de répétition enregistrée (`quotidien`, `hebdo:1,3,5` ou vide) d'après le formulaire.
  // Répétition inconnue (écrite par une version plus récente) : renvoyée telle quelle.
  let keptRepeat = "";

  function repeatValue() {
    if (repeatSelect.value === "" && keptRepeat) return keptRepeat;
    if (repeatSelect.value !== "hebdo") return repeatSelect.value;
    const days = dayChecks.filter((c) => c.checked).map((c) => c.value);
    return days.length ? `hebdo:${days.join(",")}` : "hebdo:";
  }

  function showRepeatDays() {
    daysBox.hidden = repeatSelect.value !== "hebdo";
  }

  function setRepeat(value) {
    const days = value?.startsWith("hebdo:") ? value.slice(6).split(",") : [];
    repeatSelect.value = value === "quotidien" ? "quotidien" : days.length ? "hebdo" : "";
    keptRepeat = value && !repeatSelect.value ? value : "";
    for (const c of dayChecks) c.checked = days.includes(c.value);
    showRepeatDays();
  }

  repeatSelect.addEventListener("change", () => {
    keptRepeat = "";
    showRepeatDays();
    // Premier choix « Certains jours » : le jour d'aujourd'hui (ou de l'heure prévue) est coché.
    if (repeatSelect.value === "hebdo" && !dayChecks.some((c) => c.checked)) {
      const base = fromInputValue(dueInput.value) ?? Date.now();
      dayChecks[(new Date(base).getDay() + 6) % 7].checked = true;
    }
  });

  // « tous les jours », « chaque lundi, mercredi ».
  function describeRepeat(value) {
    if (value === "quotidien") return "Tous les jours";
    const days = value?.startsWith("hebdo:") ? value.slice(6).split(",").map(Number) : [];
    if (!days.length) return null;
    return `Chaque ${days.map((d) => DAY_NAMES[d - 1]).filter(Boolean).join(", ")}`;
  }

  function resetForm() {
    editingId = null;
    keptRepeat = "";
    form.reset();
    showRepeatDays();
    saveButton.textContent = "Ajouter";
    showError(null);
    window.__ui?.fermer(form);
  }

  function startEdit(task) {
    editingId = task.id;
    titleInput.value = task.title;
    assigneeSelect.value = task.assignee;
    dueInput.value = task.due_at == null ? "" : toInputValue(task.due_at);
    durationInput.value = task.duration_min ?? "";
    groupInput.value = task.group ?? "";
    setRepeat(task.repeat);
    saveButton.textContent = "Enregistrer";
    window.__ui?.ouvrir(form);
    titleInput.focus();
  }

  // 90 -> « 1 h 30 », 45 -> « 45 min ».
  function formatDuration(minutes) {
    const h = Math.floor(minutes / 60);
    const m = minutes % 60;
    if (h === 0) return `${m} min`;
    return m === 0 ? `${h} h` : `${h} h ${String(m).padStart(2, "0")}`;
  }

  // Heure de fin ; avec la date si elle tombe un autre jour que le début.
  function formatEnd(startMs, endMs) {
    const sameDay = new Date(startMs).toDateString() === new Date(endMs).toDateString();
    return sameDay ? new Date(endMs).toLocaleTimeString("fr-FR", { timeStyle: "short" }) : formatDate(endMs);
  }

  function meta(task) {
    const parts = [task.assignee ? `Pour ${task.assignee}` : "Tous les deux"];
    const repeat = task.due_at != null && !task.done ? describeRepeat(task.repeat) : null;
    if (repeat) {
      const late = task.due_at <= Date.now();
      parts.push(`${repeat} · ${late ? "à faire depuis" : "prochaine fois"} le ${formatDate(task.due_at)}`);
      if (task.done_at != null) parts.push(`Dernière fois : ${task.done_by || "?"} le ${formatDate(task.done_at)}`);
    } else if (task.done) {
      parts.push(`Faite par ${task.done_by || "?"} le ${formatDate(task.done_at ?? task.updated_at)}`);
    } else if (task.due_at != null) {
      const late = task.due_at <= Date.now();
      parts.push(`${late ? "En retard depuis" : "Prévue"} le ${formatDate(task.due_at)}`);
    }
    if (task.duration_min != null) {
      // Avec une heure prévue, on ajoute l'heure de fin.
      const end = task.due_at != null && !task.done ? ` (fin vers ${formatEnd(task.due_at, task.due_at + task.duration_min * 60_000)})` : "";
      parts.push(`Durée ${formatDuration(task.duration_min)}${end}`);
    }
    return parts.join(" · ");
  }

  async function run(action) {
    showError(null);
    try {
      await action();
    } catch (e) {
      showError(String(e));
      return false;
    }
    await refresh();
    return true;
  }

  // Tâches rangées par groupe (ordre alphabétique, « Sans groupe » à la fin) ;
  // l'ordre du cœur est gardé dans chaque groupe. Sans aucun groupe : liste simple.
  const NO_GROUP = "Sans groupe";
  const compareNames = (a, b) => a.localeCompare(b, "fr", { sensitivity: "base" });
  // Première graphie vue pour chaque nom, sans tenir compte de la casse.
  const spellings = new Map();
  function canonical(group) {
    if (!group) return "";
    const key = group.toLocaleLowerCase("fr");
    if (!spellings.has(key)) spellings.set(key, group);
    return spellings.get(key);
  }
  function sections(tasks) {
    const byGroup = new Map();
    for (const task of tasks) {
      // « Travail » et « travail » (écrits sur deux appareils) forment un seul groupe.
      const key = canonical(task.group);
      if (!byGroup.has(key)) byGroup.set(key, []);
      byGroup.get(key).push(task);
    }
    const names = [...byGroup.keys()].filter((k) => k !== "").sort(compareNames);
    if (names.length === 0) return [[null, tasks]];
    if (byGroup.has("")) names.push("");
    return names.map((name) => [name === "" ? NO_GROUP : name, byGroup.get(name)]);
  }

  // Groupes repliés sur cet appareil (noms en minuscules).
  const FOLDED_KEY = "taches-groupes-replies";
  function foldedGroups() {
    try {
      return new Set(JSON.parse(localStorage.getItem(FOLDED_KEY) ?? "[]"));
    } catch {
      return new Set();
    }
  }
  function saveFolded(set) {
    try {
      localStorage.setItem(FOLDED_KEY, JSON.stringify([...set]));
    } catch {
      // Stockage indisponible : l'état n'est simplement pas retenu.
    }
  }

  // Un bloc repliable par groupe, avec le nombre de tâches à faire et le temps estimé.
  function groupBlock(name, tasks, folded) {
    const li = document.createElement("li");
    li.className = "groupe-bloc";
    const details = document.createElement("details");
    const key = name.toLocaleLowerCase("fr");
    details.open = !folded.has(key);
    details.addEventListener("toggle", () => {
      const set = foldedGroups();
      if (details.open) set.delete(key);
      else set.add(key);
      saveFolded(set);
    });

    const todo = tasks.filter((t) => !t.done);
    const minutes = todo.reduce((sum, t) => sum + (t.duration_min ?? 0), 0);
    const summary = document.createElement("summary");
    const title = document.createElement("h3");
    title.textContent = name;
    const info = document.createElement("span");
    info.className = "meta";
    info.textContent = `${todo.length} à faire` + (minutes > 0 ? ` · ${formatDuration(minutes)}` : "");
    summary.append(title, info);
    if (name !== NO_GROUP) {
      const add = window.__ui.iconButton("ajouter", `Ajouter une tâche dans « ${name} »`);
      add.addEventListener("click", (event) => {
        // Ne pas replier le groupe : on ouvre le formulaire avec ce groupe.
        event.preventDefault();
        event.stopPropagation();
        resetForm();
        groupInput.value = name;
        window.__ui?.ouvrir(form);
        titleInput.focus();
      });
      summary.append(add);
    }

    const inner = document.createElement("ul");
    inner.className = "taches-groupe";
    inner.append(...tasks.map(taskRow));
    details.append(summary, inner);
    li.append(details);
    return li;
  }

  function render(tasks) {
    spellings.clear();
    groupOptions.replaceChildren(
      ...[...new Set(tasks.map((t) => canonical(t.group)).filter(Boolean))].sort(compareNames).map((g) => {
        const o = document.createElement("option");
        o.value = g;
        return o;
      }),
    );
    const folded = foldedGroups();
    const blocks = sections(tasks);
    list.replaceChildren(
      ...blocks.flatMap(([name, group]) => (name == null ? group.map(taskRow) : [groupBlock(name, group, folded)])),
    );
    $("tasks-empty").hidden = tasks.length > 0;
  }

  function taskRow(task) {
    const li = document.createElement("li");
    li.className = "task";
    li.classList.toggle("done", task.done);
    li.classList.toggle("late", !task.done && task.due_at != null && task.due_at <= Date.now());
    if (justChecked.delete(task.id)) li.classList.add("vient-cocher");

    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = task.done;
    check.setAttribute("aria-label", task.done ? `Décocher « ${task.title} »` : `Cocher « ${task.title} »`);
    check.addEventListener("change", async () => {
      check.disabled = true;
      if (check.checked) justChecked.add(task.id);
      const ok = await run(() => invoke("set_task_done", { id: task.id, done: check.checked, by: me() }));
      if (!ok) {
        justChecked.delete(task.id);
        check.checked = !check.checked;
        check.disabled = false;
      }
    });

    const text = document.createElement("div");
    text.className = "text";
    const title = document.createElement("span");
    title.className = "title";
    title.textContent = task.title;
    const info = document.createElement("span");
    info.className = "meta";
    info.textContent = meta(task);
    text.append(title, info);

    const edit = window.__ui.iconButton("modifier", `Modifier « ${task.title} »`);
    edit.addEventListener("click", () => startEdit(task));

    const del = window.__ui.iconButton("supprimer", `Supprimer « ${task.title} »`, "danger");
    del.addEventListener("click", async () => {
      del.disabled = true;
      await window.__ui.sortie(li);
      const ok = await run(() => invoke("delete_task", { id: task.id }));
      if (!ok) {
        del.disabled = false;
        li.classList.remove("sortie");
      } else if (editingId === task.id) resetForm();
    });

    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(edit, del);

    li.append(check, text, actions);
    return li;
  }

  async function refresh() {
    try {
      render(await invoke("list_tasks"));
    } catch (e) {
      showError(String(e));
    }
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (saveButton.disabled) return;
    // Le formulaire est en `novalidate` : la validation native de
    // datetime-local de WebKitGTK bloque parfois l'envoi sans rien afficher.
    if (dueInput.validity.badInput) {
      showError("La date du rappel est incomplète.");
      return;
    }
    const args = {
      title: titleInput.value,
      assignee: assigneeSelect.value,
      dueAt: fromInputValue(dueInput.value),
      group: groupInput.value,
      durationMin: durationInput.value.trim() === "" ? null : Number(durationInput.value),
      repeat: repeatValue(),
    };
    if (args.repeat === "hebdo:") {
      showError("Choisis au moins un jour de la semaine.");
      return;
    }
    if (args.durationMin !== null && !Number.isInteger(args.durationMin)) {
      showError("La durée doit être un nombre entier de minutes.");
      return;
    }
    saveButton.disabled = true;
    const ok = await run(() =>
      editingId
        ? invoke("update_task", { id: editingId, ...args })
        : invoke("add_task", { author: me(), ...args }),
    );
    saveButton.disabled = false;
    if (ok) resetForm();
  });

  cancelButton.addEventListener("click", resetForm);

  refresh();
  // « En retard » change avec l'heure, même sans modification.
  // Seulement si l'écran est affiché (batterie) : rattrapé en y revenant.
  const affiche = () => !document.hidden && window.__ui?.ecran() === "taches";
  setInterval(() => {
    if (affiche()) refresh();
  }, 60_000);
  document.addEventListener("ecran", ({ detail }) => {
    if (detail === "taches") refresh();
  });
  document.addEventListener("visibilitychange", () => {
    if (affiche()) refresh();
  });
  tauri.event?.listen("docs-changed", (event) => {
    if (event.payload?.includes("tasks")) refresh();
  });
  // Tâche cochée depuis l'accueil.
  document.addEventListener("donnees-modifiees", (event) => {
    if (event.detail?.includes("tasks")) refresh();
  });
})();
