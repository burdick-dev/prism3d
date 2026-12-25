import { html, nothing, type TemplateResult } from "lit";
import { learnMore, settingHelp } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import type { Notice } from "./changes";
import {
  day,
  type Invite,
  type NewInvite,
  type Passkey,
  type Person,
  type PersonalCode,
  type Roster,
  signsInWith,
  until,
} from "./roster";

interface PersonRow {
  readonly person: Person;
  readonly own: boolean;
  readonly admin: boolean;
  readonly divider: boolean;
  readonly standalone: boolean;
  readonly busy: boolean;
  readonly grants: TemplateResult | typeof nothing;
  readonly passkeys: Omit<Passkeys, "person" | "busy">;
  readonly remove: (event: Event) => void;
  readonly device: () => void;
  readonly recovery: () => void;
}

export function personRow(row: PersonRow) {
  const { person, own, divider, grants, passkeys, busy } = row;
  return html`<article class="provider settings-page-people-row ${divider ? "settings-page-people-divider" : ""}" aria-label=${person.name}>
    ${personSummary(row)}
    ${personActions(row)}
    ${grants}
    ${own ? ownPasskeys({ ...passkeys, person, busy }) : nothing}
  </article>`;
}

function personSummary({ person, own, admin, standalone }: PersonRow) {
  const role = person.suspended ? "Suspended" : person.workshop_role === "admin" ? "Admin" : "Member";
  return html`
    <div>
      <p class="provider-name">${person.name}${own ? html`<span class="settings-page-people-you"> · You</span>` : nothing}
        ${admin || !standalone ? html`<span class="settings-page-people-role">${role}</span>` : nothing}</p>
      <p>${own ? signsInWith(person) : "Personal sign-in methods are private."}</p>
    </div>`;
}

function personActions({ own, admin, busy, device, recovery, remove }: PersonRow) {
  if (!own && !admin) return nothing;
  return html`<div class="settings-page-people-row-actions">
      ${
        own
          ? html`
        <button type="button" class="secondary" ?disabled=${busy} @click=${device}>Add a device</button>
        <button type="button" class="secondary" ?disabled=${busy} @click=${recovery}>Recovery code</button>
        ${settingHelp("Account recovery", "Making a code replaces your previous code. Using it replaces all your passkeys and signs you out elsewhere.", settingsHelp["account-recovery"])}`
          : nothing
      }
      ${admin ? html`<button type="button" class="secondary" ?disabled=${busy} @click=${remove}>Remove</button>` : nothing}
    </div>`;
}

function inviteRow(invite: Invite, busy: boolean, withdraw: () => void) {
  return html`<article class="provider settings-page-people-row settings-page-people-divider" aria-label="Invite code">
    <div><p class="provider-name">Invite code</p><p>Made ${day(invite.created_at)} · ends ${day(invite.expires_at)}</p></div>
    <div class="settings-page-people-row-actions">
      <button type="button" class="secondary" ?disabled=${busy} @click=${withdraw}>Withdraw</button>
    </div>
  </article>`;
}

export function rosterRows(
  list: Roster,
  person: (person: Person, index: number) => TemplateResult,
  busy: boolean,
  withdraw: (id: string) => void,
) {
  return html`<div class="providers settings-page-people-rows">
    ${list.people.map(person)}
    ${list.invites.map((invite) => inviteRow(invite, busy, () => withdraw(invite.id)))}
  </div>`;
}

function issuedInvite(invite: NewInvite) {
  return html`<div class="settings-page-people-code" role="status" data-code="invite">
    <p>Give this code to the person you are inviting. It works once, until ${day(invite.expires_at)}, and is not shown again.</p>
    <code class="settings-page-people-code-value">${invite.code}</code>
  </div>`;
}

export function invites(create: () => void, invite: NewInvite | undefined, busy: boolean) {
  return html`<div class="actions settings-page-people-actions">
    <button type="button" class="settings-page-people-invite" aria-disabled=${busy ? "true" : "false"}
      @click=${create}>Create invite code</button>
  </div>${invite ? issuedInvite(invite) : nothing}`;
}

export function heading(admin: boolean, standalone: boolean | undefined) {
  const personal = standalone
    ? "Passkeys and recovery codes for your own profile. Only you can change them."
    : "Manage your passkeys and save a personal recovery code.";
  return html`<header class="section-head settings-page-card-head">
    <div class="settings-page-heading-row"><h2 class="settings-page-card-title" id="settings-people-heading">${admin ? "People" : "My devices"}</h2>
      <span class="settings-page-scope">${admin ? "Workshop" : "Your profile"}</span></div>
    <p>${admin ? "Invite Members and manage access. Only a profile’s owner can manage its sign-in methods." : personal}</p>
    ${learnMore(settingsHelp.people)}
  </header>`;
}

export function warning(failed: boolean, stale: boolean, notice: Notice | undefined) {
  return html`
    ${
      failed
        ? html`<p class="banner" role="alert" data-code="unread">
      People could not be read. Reload to try again. ${stale ? "The list below may be out of date." : ""}</p>`
        : nothing
    }
    ${notice ? html`<p class="banner" role="alert" data-code=${notice.code}>${notice.message}</p>` : nothing}`;
}

export function issuedCode(code: PersonalCode, dismiss: () => void) {
  return html`<div class="settings-page-people-code" role="status" data-code=${code.expires_at ? "device" : "recovery"}>
    <p>${
      code.expires_at
        ? `Enter this code on your new device. It works once, until ${until(code.expires_at)}.`
        : "Save this recovery code offline. It replaces your previous code. Using it replaces all passkeys and signs out your other sessions."
    }
      Enter it under Adding a device? on the sign-in page. It will not be shown again.</p>
    <code class="settings-page-people-code-value">${code.code}</code>
    <button type="button" class="secondary" @click=${dismiss}>Done</button>
  </div>`;
}

interface Passkeys {
  readonly person: Person;
  readonly editing: ReadonlyMap<string, string>;
  readonly busy: boolean;
  readonly edit: (id: string, draft: string | undefined) => void;
  readonly rename: (id: string, label: string) => void;
  readonly remove: (event: Event, passkey: Passkey) => void;
}

function ownPasskeys(props: Passkeys) {
  const { person } = props;
  if (!person.passkeys.length) return nothing;
  return html`<ul class="settings-page-people-passkeys" aria-label="${person.name}'s passkeys">
    ${person.passkeys.map((passkey) => {
      const draft = props.editing.get(passkey.id);
      return html`<li class="settings-page-people-passkey" aria-label=${passkey.label}>
        ${draft === undefined ? passkeyDetails(passkey, props) : renameForm(passkey.id, draft, props)}
      </li>`;
    })}
  </ul>`;
}

function renameForm(id: string, draft: string, { busy, edit, rename }: Passkeys) {
  const submit = (event: Event) => {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const value = new FormData(event.currentTarget).get("label");
    if (typeof value === "string") rename(id, value.trim());
  };
  const changed = (event: Event) => {
    if (event.currentTarget instanceof HTMLInputElement) edit(id, event.currentTarget.value);
  };
  return html`<form class="settings-page-people-rename" @submit=${submit}>
    <label class="settings-page-people-rename-label">Passkey name
      <input name="label" .value=${draft} @input=${changed} required maxlength="60" autocomplete="off">
    </label>
    <div class="settings-page-people-row-actions">
      <button type="submit" ?disabled=${busy}>Save</button>
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => edit(id, undefined)}>Cancel</button>
    </div>
  </form>`;
}

function passkeyDetails(passkey: Passkey, { busy, edit, remove, person }: Passkeys) {
  const used = passkey.last_used_at ? `last used ${day(passkey.last_used_at)}` : "not used yet";
  return html`
    <div><p class="provider-name">${passkey.label}</p><p class="settings-page-people-passkey-detail">
      Added ${day(passkey.created_at)} · ${used}</p></div>
    <div class="settings-page-people-row-actions">
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => edit(passkey.id, passkey.label)}>Rename</button>
      ${
        person.passkeys.length > 1
          ? html`<button type="button" class="secondary" ?disabled=${busy} @click=${(event: Event) => remove(event, passkey)}>
            Remove</button>`
          : nothing
      }
    </div>`;
}
