import { html, nothing } from "lit";
import type { DestinationId } from "./api";
import { blocked } from "./capacity";
import { card, editor, row, type Screen, type View } from "./controls";

function location(view: View, id: DestinationId | null) {
  return view.data.locations.find((item) => item.id === id);
}

export function name(view: View, id: DestinationId | null) {
  if (id === null) return "Not set";
  return location(view, id)?.name ?? "Missing destination";
}

export function allowed(view: View, id: DestinationId) {
  const item = location(view, id);
  return !!item && !blocked(item);
}

// A select's value can only be applied after Lit has inserted all the options.
export function syncPickers(root: HTMLElement) {
  for (const select of root.querySelectorAll<HTMLSelectElement>("select[data-storage-choice]")) {
    const choice = select.dataset["storageChoice"] ?? "";
    if (select.value !== choice) select.value = choice;
  }
}

export function picker(view: View, label: string, key: string, selected: string, select: (id: DestinationId) => void) {
  return html`<label class="text-field">${label}
    <select name=${key} data-storage-choice=${allowed(view, selected) ? selected : ""} required @change=${(
      event: Event,
    ) => {
      if (event.currentTarget instanceof HTMLSelectElement) select(event.currentTarget.value);
      view.update();
    }}>
      <option value="">Choose a destination</option>
      ${view.data.locations.map((item) => {
        const reason = blocked(item);
        return html`<option value=${item.id} ?disabled=${!!reason}>
          ${item.name}${reason ? ` · ${reason}` : ""}
        </option>`;
      })}
    </select>
  </label>`;
}

export function unavailable(view: View) {
  return view.data.locations.filter(blocked).map(
    (item) => html`<p>${item.name} · ${blocked(item)}.
    Restore and check it before selecting it.</p>`,
  );
}

export function defaults(view: View) {
  const { projects, suggestion } = view.data;
  return html`
    ${
      suggestion
        ? row(view, "suggest", "New content", `Suggested destination · ${name(view, suggestion.id)}`, {
            kind: "default",
            action: "suggest",
            selected: "",
            current: suggestion.id,
            revision: suggestion.revision,
          })
        : nothing
    }
    ${
      projects
        ? row(view, "projects", "New projects", `Default destination · ${name(view, projects.default_id)}`, {
            kind: "default",
            action: "make_default",
            selected: "",
            current: projects.default_id,
            revision: projects.revision,
          })
        : nothing
    }`;
}

export function defaultEditor(view: View, page: Extract<Screen, { kind: "default" }>) {
  const workshop = page.action === "suggest";
  const fields = html`
    <p>Current default: ${name(view, page.current)}</p>
    <p>${
      workshop
        ? "Only apps using the workshop default are affected. Assigned defaults do not change."
        : "Only new projects are affected."
    } Nothing already stored will move.</p>
    ${picker(view, "Destination", "destination", page.selected, (id) => {
      page.selected = id;
    })}
    ${unavailable(view)}
    ${page.selected ? html`<p>Change the default to ${name(view, page.selected)}?</p>` : nothing}`;
  const valid = allowed(view, page.selected) && page.selected !== page.current;
  return card(
    workshop ? "Default for new content" : "Default for new projects",
    editor(
      view,
      fields,
      "Make default",
      () => {
        if (valid) return { action: page.action, id: page.selected, revision: page.revision };
        return undefined;
      },
      !valid,
    ),
  );
}
