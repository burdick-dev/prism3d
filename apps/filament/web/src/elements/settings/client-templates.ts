import { html, nothing } from "lit";
import { areas, type Client, clientLine, type Registration, scopeLine } from "../../settings/clients";
import { actions, button, type CopyState, copyable, field, row, submit } from "./card";

export function clientRows(entries: Client[] | undefined, busy: boolean, revoke: (client: Client) => void) {
  if (!entries?.length) return nothing;
  return html`<div class="filament-settings-rows">
    ${entries.map((client) =>
      row(
        client.name,
        scopeLine(client.scopes),
        clientLine(client),
        button("Revoke", () => revoke(client), { secondary: true, disabled: busy, name: `Revoke ${client.name}` }),
      ),
    )}
  </div>`;
}

export function registrationForm(busy: boolean, register: (event: SubmitEvent) => void, cancel: () => void) {
  return html`<form @submit=${register}>
    <div class="filament-settings-fields">
      ${field("name", "Name", 80)}
      <fieldset class="filament-settings-permissions">
        <legend class="filament-settings-name">What it may do</legend>
        <ul class="filament-settings-list">
          ${areas.map(
            (area) => html`<li class="filament-settings-area">
              <div class="filament-settings-area-description">
                <p class="filament-settings-name">${area.name}</p><p class="filament-settings-quiet">${area.what}</p>
              </div>
              ${tick(area, "read")}
              ${area.write ? tick(area, "write") : nothing}
            </li>`,
          )}
        </ul>
      </fieldset>
    </div>
    ${actions(submit("Register", busy), button("Cancel", cancel, { secondary: true, disabled: busy }))}
  </form>`;
}

function tick(area: (typeof areas)[number], access: "read" | "write") {
  return html`<label class="filament-settings-tick">
    <input class="filament-settings-checkbox" type="checkbox" name="scope" aria-label=${`${area.name}: ${access}`} value=${`${area.key}:${access}`} />
    ${access === "read" ? "Read" : "Write"}
  </label>`;
}

export type CopyFeedback = { readonly message: string; readonly state: CopyState };

export function shownSecret(
  secret: Registration,
  address: string | null,
  feedback: CopyFeedback | undefined,
  report: (message: string, state: CopyState) => void,
  done: () => void,
) {
  return html`
    <div class="filament-settings-well" role="status">
      <p>Copy these into ${secret.name} now. The secret is not shown again; if it is lost, revoke the client and register it again.</p>
      ${copyable("Client id", secret.id, report)}
      ${copyable("Secret", secret.secret, report)}
      ${
        address
          ? copyable("Token address", address, report)
          : html`<p>Use the integration address configured by your administrator for tokens, not the Home Assistant sidebar address.</p>`
      }
      <p class="filament-settings-quiet" aria-live="polite" data-state=${feedback?.state ?? nothing}>${feedback?.message}</p>
    </div>
    ${actions(button("Done", done))}
  `;
}
