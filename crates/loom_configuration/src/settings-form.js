// Only some managed fields are editable. A PUT must preserve the rest of the same revision.
const form = document.getElementById("config-form");
const message = document.getElementById("message");
const submit = form.querySelector('button[type="submit"]');
const revision = form.elements.namedItem("expected_revision");

function editedConfig() {
  const config = JSON.parse(form.dataset.config);
  for (const field of form.querySelectorAll("[data-config-path]")) {
    const path = field.dataset.configPath.split(".");
    const key = path.pop();
    const parent = path.reduce((node, part) => Object.hasOwn(node, part) ? node[part] : null, config);
    if (!parent || !Object.hasOwn(parent, key)) throw Error("The configuration form is out of date. Reload this page.");
    if (field.type === "checkbox") parent[key] = field.checked;
    else if (typeof parent[key] === "number") {
      const number = Number(field.value);
      if (!field.value.trim() || !Number.isFinite(number)) throw Error(`Invalid number: ${field.dataset.configPath}`);
      parent[key] = number;
    } else if (parent[key] !== null || field.value !== "") parent[key] = field.value;
  }
  return config;
}

form.addEventListener("submit", async event => {
  event.preventDefault();
  if (submit.disabled) return;
  submit.disabled = true;
  try {
    const expected = Number(revision.value);
    if (!Number.isSafeInteger(expected) || expected < 1) throw Error("Invalid configuration revision. Reload this page.");
    const response = await fetch(form.dataset.endpoint, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ expected_revision: expected, config: editedConfig() }),
    });
    if (!response.ok) throw Error((await response.text()) || `Save failed (HTTP ${response.status}).`);
    const saved = await response.json();
    const next = saved?.document?.revision;
    if (saved?.ok !== true || !Number.isSafeInteger(next) || next !== expected + 1
      || !saved.config || typeof saved.config !== "object" || Array.isArray(saved.config)) {
      throw Error("Invalid save confirmation. Reload this page before continuing.");
    }
    form.dataset.config = JSON.stringify(saved.config);
    revision.value = String(next);
    message.textContent = "Saved.";
  } catch (error) {
    message.textContent = error instanceof Error ? error.message : String(error);
  } finally {
    submit.disabled = false;
  }
});
