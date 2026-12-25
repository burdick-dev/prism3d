import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import {
  type ConnectionAction,
  canKeepToken,
  type Draft,
  type Problem,
  type Saved,
  type Status,
} from "./connection-api";
import { connectionForm, connectionState, savedSummary } from "./connection-view";
import { confirmation } from "./dialog";
import { banner, dataOf, failureOf } from "./view";

type Sensors = (configured: boolean, canAdd: boolean, testing: boolean) => HTMLElement;
export type Removal = { revision: string; error: string | null };

export function connectionMode(settings: SectionContext | undefined) {
  if (!settings?.climate) return undefined;
  if (settings.ingressPath) return "automatic";
  return settings.session.access.role === "admin" ? "manual" : undefined;
}
export type ManualView = {
  id: string;
  standalone: boolean;
  value: ReadValue<Saved | null> | undefined;
  draft: Draft;
  editing: boolean;
  pending: ConnectionAction["kind"] | null;
  completed: "saved" | "removed" | null;
  error: Problem | null;
  removal: Removal | null;
  sensors: Sensors;
  retry: () => void;
  change: (draft: Partial<Draft>) => void;
  save: () => void;
  cancel: () => void;
  perform: (action: ConnectionAction) => void;
  openEditor: (url: string) => void;
  openRemoval: (event: Event, revision: string) => void;
  cancelRemoval: () => void;
};

export function automaticConnection(
  id: string,
  value: ReadValue<Status> | undefined,
  admin: boolean,
  sensors: Sensors,
) {
  const status: Status = dataOf(value) ?? { state: value?.status === "failed" ? "disconnected" : "checking" };
  return html`${header(id, "Home Assistant")}
    <div class="ha-app-status settings-page-ha-app-status" role="status" data-state=${status.state}>
      ${connectionState(status, true)}
      ${
        status.state === "disconnected"
          ? html`<p class="settings-page-ha-status-copy">Your inventory keeps working. Climate and dryer meter readings come back when Home Assistant answers.</p>`
          : nothing
      }
      ${status.state === "not_connected" ? html`<p class="settings-page-ha-status-copy">${appHelp(admin)}</p>` : nothing}
    </div>
    <p class="ha-identity settings-page-ha-identity">${appIdentity(admin)}</p>
    ${admin ? sensors(true, status.state === "connected", status.state === "checking") : nothing}`;
}

export function manualConnection(view: ManualView) {
  const { id, editing, standalone, value, removal } = view;
  const saved = dataOf(value);
  const statusId = `${id}-status`;
  return html`
    ${header(
      id,
      editing ? "Edit Home Assistant connection" : "Home Assistant",
      saved && !editing ? statusId : undefined,
      connectionDescription(editing, standalone),
    )}
    ${manualBody(view, saved, statusId)}
    ${removal && removalDialog(view, removal)}`;
}

function header(id: string, title: string, statusId?: string, description?: string) {
  return html`<header class="section-head settings-page-card-head">
    <div class="settings-heading-row settings-page-heading-row">
      <h2 class="settings-page-card-title" id=${`${id}-heading`} tabindex="-1" aria-describedby=${statusId ?? nothing}>${title}</h2>
      <span class="settings-scope settings-page-scope">Workshop</span>
    </div>
    ${description ? html`<p class="settings-page-ha-description">${description}</p>` : nothing}
    ${learnMore(settingsHelp["home-assistant"])}
  </header>`;
}

function manualBody(view: ManualView, saved: Saved | null | undefined, statusId: string) {
  const { editing, pending, sensors, standalone } = view;
  const problem = failureOf(view.value);
  if (saved === undefined) return readMessage(problem, view.retry);
  const notice = connectionNotice(problem, view.error, view.completed);
  if (saved && !editing) {
    const state = saved.status.state;
    return html`${savedSummary({
      saved,
      statusId,
      notice,
      standalone,
      busy: pending !== null,
      testing: pending === "test",
      test: () => view.perform({ kind: "test", url: saved.url }),
      edit: () => view.openEditor(saved.url),
      remove: (event) => view.openRemoval(event, saved.revision),
    })}
    ${sensors(true, !problem && (state === "connected" || state === "unchecked"), !!pending || state === "checking")}`;
  }
  return html`${connectionForm({
    ...view,
    canKeep: canKeepToken(view.draft, saved),
    busy: pending !== null,
    notice,
  })}${editing ? nothing : sensors(false, false, false)}`;
}

function readMessage(error: Error | null, retry: () => void) {
  if (!error) return html`<p class="quiet" role="status">Loading Home Assistant settings…</p>`;
  return html`<div class="ha-panel settings-page-ha-panel">
    ${banner(error.message, "read_failed")}
    <button type="button" class="secondary settings-page-ha-secondary" @click=${retry}>Retry</button>
  </div>`;
}

function connectionNotice(problem: Error | null, error: Problem | null, completed: ManualView["completed"]) {
  const stale = problem && `${problem.message} The status may be out of date.`;
  const message = [error?.message, stale].filter(Boolean).join(" ");
  if (message) return banner(message, error?.code ?? "read_failed");
  return completed ? html`<p role="status">Connection ${completed}.</p>` : nothing;
}

function removalDialog(view: ManualView, removal: Removal) {
  const product = view.standalone ? "Filament" : "Prism3D";
  return confirmation(
    `${view.id}-remove`,
    "Remove connection",
    `Remove the saved Home Assistant address and token from ${product}? Nothing is changed in Home Assistant.`,
    view.pending === "remove",
    removal.error,
    view.cancelRemoval,
    () => view.perform({ kind: "remove", revision: removal.revision }),
  );
}

function connectionDescription(editing: boolean, standalone: boolean) {
  if (editing) {
    return "Change the address or replace the token. The saved connection stays in use until the new one passes its test.";
  }
  return standalone
    ? "Connect Home Assistant to show climate and dryer meter readings in Filament places."
    : "Connect Home Assistant to find workshop sensors.";
}

function appHelp(admin: boolean) {
  return admin
    ? "Check the Filament App configuration in Home Assistant. There is nothing to enter here."
    : "Ask a Home Assistant administrator to check the Filament App configuration. There is nothing to enter here.";
}

function appIdentity(admin: boolean) {
  return admin
    ? "Home Assistant manages sign-in. Home Assistant administrators are Filament Admins; other authorized users are Members."
    : "Home Assistant manages sign-in. You are a Member here. A Home Assistant administrator decides who can open Filament.";
}
