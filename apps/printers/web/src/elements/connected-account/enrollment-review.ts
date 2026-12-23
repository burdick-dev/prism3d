import { html, nothing } from "lit";
import type { Check, Enrollment, Passed, Printer } from "../../settings/prusa-api";

export const rowClass = "prusa-row printers-connected-account-printer";
export const small = (text: string) => html`<small class="printers-connected-account-small">${text}</small>`;

const outcomes = {
  passed: "Passed",
  offline: "Failed · Offline",
  unavailable: "Failed · Unavailable through Prusa Connect",
  already_added: "Already added",
};

export function printerCount(count: number) {
  return `${count} printer${count === 1 ? "" : "s"}`;
}

export function checkedRow([printer, check]: [Printer, Check]) {
  const organization = printer.organization_id ? `Organization · ${printer.organization_id}` : "Personal";
  return html`<div class=${rowClass}><span>
    ${printer.name}${small(`${outcomes[check.status]} · ${organization}`)}
    ${check.status === "passed" && check.local ? html`<strong>Link to ${check.local.name}</strong>` : nothing}
  </span></div>`;
}

export function confirmationRow(item: Enrollment, accountName: string, local: string | undefined, added: boolean) {
  return html`<div class=${rowClass}><span>${item.name}
    ${local ? small(`${added ? "Linked to" : "Link to"} ${local}`) : nothing}
    ${small(`${item.location ?? "No location"} · Through ${accountName}${item.organization_id ? ` · Organization · ${item.organization_id}` : ""}`)}
  </span></div>`;
}

export function wording(passed: Passed[]) {
  const links = passed.flatMap(({ local }) => (local ? [local.name] : []));
  const count = printerCount(passed.length);
  if (!links.length)
    return {
      prompt: `Add ${count} to your Printers page?`,
      action: `Add ${count}`,
      pending: "Adding…",
      done: `${count} added for your profile.`,
    };
  const standalone = passed.length - links.length;
  const action = standalone
    ? `Add ${printerCount(standalone)} and link ${printerCount(links.length)}`
    : links.length === 1
      ? `Link to ${links[0]}`
      : `Link ${count}`;
  return { prompt: `${action}?`, action, pending: "Linking…", done: "Prusa Connect changes saved for your profile." };
}
