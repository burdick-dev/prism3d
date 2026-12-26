import type { ReadValue, Resource } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { host, json, listOf, record, SettingsReadError, text } from "../sign-in/session";
import type { Change, GrantRole, Notice } from "./changes";
import type { Person } from "./roster";

interface Printer {
  readonly id: string;
  readonly name: string;
}

export const printerList: Resource<readonly Printer[]> = {
  // The collection root is `/api/printers` (no slash), outside the printers subresource base.
  owner: host,
  key: ["printers", "access-choices"],
  staleTime: 0,
  async read({ request }) {
    const response = await request("printers");
    if (!response.ok) throw new SettingsReadError(response.status);
    const value = await json(response);
    if (!listOf(value, isPrinter)) throw new Error("Invalid printer list");
    return value.map(({ id, name }) => ({ id, name }));
  },
};

function isPrinter(value: unknown): value is Printer {
  return record(value) && text(value["id"]) && text(value["name"]);
}

export interface Draft {
  readonly version: number;
  role: GrantRole;
  printerIds: readonly string[] | null;
  notice?: Notice | undefined;
}

export function draftFor(person: Person, hasPrinters: boolean): Draft {
  return {
    role: person.suspended ? "suspended" : person.workshop_role,
    printerIds: hasPrinters ? person.printer_ids : [],
    version: person.access_version,
  };
}

interface Editor {
  readonly person: Person;
  readonly own: boolean;
  readonly busy: boolean;
  readonly hasPrinters: boolean;
  readonly standaloneFilament: boolean;
  readonly draft: Draft;
  readonly printers: ReadValue<readonly Printer[]> | undefined;
  readonly changed: () => void;
  readonly close: () => void;
  readonly save: () => void;
}

export function grantView(
  person: Person,
  own: boolean,
  state: {
    readonly drafts: Map<string, Draft>;
    readonly busy: boolean;
    readonly hasPrinters: boolean;
    readonly standaloneFilament: boolean;
    readonly printers: Editor["printers"];
    readonly changed: () => void;
    readonly save: (change: Change) => void;
  },
) {
  const draft = state.drafts.get(person.id);
  if (!draft) {
    const open = () => {
      state.drafts.set(person.id, draftFor(person, state.hasPrinters));
      state.changed();
    };
    return html`<button type="button" class="secondary" ?disabled=${state.busy} @click=${open}>
      Change access for ${person.name}</button>`;
  }
  return editGrant({
    ...state,
    person,
    own,
    draft,
    close: () => {
      state.drafts.delete(person.id);
      state.changed();
    },
    save: () => {
      draft.notice = undefined;
      state.save({
        kind: "access",
        id: person.id,
        own,
        version: draft.version,
        role: draft.role,
        printerIds: state.hasPrinters ? draft.printerIds : [],
      });
    },
  });
}

function editGrant(form: Editor) {
  const { person, own, busy, draft, changed, close, save } = form;
  return html`
    <fieldset ?disabled=${busy} class="settings-page-people-editor">
      <legend>Access for ${person.name}</legend>
      <label class="field">${form.standaloneFilament ? "Filament role" : "Workshop role"}
        <select .value=${draft.role} @change=${(event: Event) => chooseRole(event, draft, changed)}>
          <option value="member" ?selected=${draft.role === "member"}>Member</option>
          <option value="admin" ?selected=${draft.role === "admin"}>Admin</option>
          <option value="suspended" ?selected=${draft.role === "suspended"}>Suspended</option>
        </select>
      </label>
      ${scope(form)}
      <p>Saving signs ${own ? "you" : person.name} out and revokes outstanding codes.</p>
      ${draft.notice ? html`<p class="banner" role="alert" data-code=${draft.notice.code}>${draft.notice.message}</p>` : nothing}
      <div class="settings-page-people-row-actions">
        <button type="button" data-action="secondary" @click=${close}>Cancel</button>
        <button type="button" data-action="primary" @click=${save}>${busy ? "Saving…" : "Save access"}</button>
      </div>
    </fieldset>`;
}

function chooseRole(event: Event, draft: Draft, changed: () => void) {
  const value = event.currentTarget instanceof HTMLSelectElement ? event.currentTarget.value : "";
  if (value !== "admin" && value !== "member" && value !== "suspended") return;
  draft.role = value;
  changed();
}

function scope(form: Editor) {
  switch (form.draft.role) {
    case "suspended":
      return html`<p>Cannot sign in until access is restored.</p>`;
    case "admin":
      return html`<p>${
        form.hasPrinters ? "Can manage people, equipment and all local printers." : "Can manage people and settings."
      }</p>`;
    case "member":
      return form.hasPrinters ? printerScope(form) : nothing;
    default:
      return form.draft.role satisfies never;
  }
}

function printerScope(form: Editor) {
  const { draft, changed } = form;
  const ids = draft.printerIds;
  const chooseAll = () => {
    draft.printerIds = ids === null ? [] : null;
    changed();
  };
  return html`
    <label class="checkbox"><input type="checkbox" .checked=${ids === null} @change=${chooseAll}>
      All local printers, including future printers</label>
    ${ids === null ? nothing : printerChoices(ids, form)}`;
}

function printerChoices(ids: readonly string[], { draft, printers, changed }: Editor) {
  const data = printers?.status === "ready" || printers?.status === "failed" ? printers.data : undefined;
  return html`
      ${ids.length ? nothing : html`<p>No printers selected. This Member can monitor printers but cannot operate them.</p>`}
      ${
        printers?.status === "failed"
          ? html`<p class="banner" role="alert" data-code="printers_unread">Could not load printers. Reopen to try again.</p>`
          : nothing
      }
      ${
        data
          ? data.map(
              ({ id, name }) => html`<label class="checkbox">
        <input type="checkbox" .checked=${ids.includes(id)} @change=${() => {
          draft.printerIds = ids.includes(id) ? ids.filter((value) => value !== id) : [...ids, id];
          changed();
        }}>
        ${name}
      </label>`,
            )
          : nothing
      }
      `;
}
