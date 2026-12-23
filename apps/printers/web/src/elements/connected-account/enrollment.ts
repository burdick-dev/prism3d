import { html, nothing } from "lit";
import type { Checks, Connection, Discovery, Enrollment, Job, Passed, Printer } from "../../settings/prusa-api";

const flowClass = "prusa-flow printers-connected-account-flow";
const rowClass = "prusa-row printers-connected-account-printer";
const actionsClass = "prusa-actions printers-connected-account-actions";
const fieldClass = "field printers-connected-account-field";
const small = (text: string) => html`<small class="printers-connected-account-small">${text}</small>`;

export type Review = {
  selected: Set<Printer>;
  checks?: Checks;
  drafts?: Enrollment[];
  confirming?: boolean;
  added?: boolean;
};
type Flow = {
  account: Connection;
  discovery: Discovery;
  review: Review;
  busy: boolean;
  done: string;
  start(job: Job): void;
  cancel(): void;
  update(review: Review): void;
};

export function printerCount(count: number) {
  return `${count} printer${count === 1 ? "" : "s"}`;
}

function step(id: string, text: string) {
  return html`<p tabindex="-1" data-modal-focus=${id}>${text}</p>`;
}

function byOrganization(printers: Printer[]) {
  const groups = new Map<string | null, Printer[]>();
  for (const printer of printers) {
    const group = groups.get(printer.organization_id) ?? [];
    group.push(printer);
    groups.set(printer.organization_id, group);
  }
  return groups;
}

function selection({ account, discovery, review, busy, start, cancel, update }: Flow) {
  const available = discovery.printers.filter((printer) => !printer.already_added);
  const chosen = available.filter((printer) => review.selected.has(printer));
  const groups = byOrganization(discovery.printers);
  return html`<div class=${flowClass}>
    ${step(
      "selection",
      `${printerCount(discovery.printers.length)} found on ${account.name}. Choose the ones to add.
      Nothing changes until you confirm.${discovery.truncated ? " Partial list. Prusa returned more results than Prism3D can show." : ""}`,
    )}
    <div class=${rowClass}><span>Your connection${small(`${account.name} · No extra key needed`)}</span></div>
    ${Array.from(groups, ([id, group]) => {
      const label = id === null ? "Personal" : `Organization · ${id}`;
      return html`<div class=${flowClass}><strong>${label}</strong>
        <ul class="prusa-printers printers-connected-account-printers" aria-label=${label}>
        ${group.map(
          (printer) => html`<li>
          ${
            printer.already_added
              ? html`<div class=${rowClass}><span>${printer.name}${small("Already added")}</span></div>`
              : html`<label class=${rowClass}><input type="checkbox" ?disabled=${busy}
              .checked=${review.selected.has(printer)}
              @change=${(e: Event) => {
                const selected = new Set(review.selected);
                if ((e.currentTarget as HTMLInputElement).checked) selected.add(printer);
                else selected.delete(printer);
                update({ ...review, selected });
              }}>
              <span>${printer.name}${small(printerSummary(printer))}</span>
            </label>`
          }
        </li>`,
        )}
      </ul></div>`;
    })}
    <div class=${actionsClass}>
      <button type="button" class="secondary" ?disabled=${busy} @click=${cancel}>Not now</button>
      <button type="button" class="secondary" ?disabled=${busy || !available.length}
        @click=${() => update({ ...review, selected: new Set(available) })}>Select all available</button>
      <button type="button" ?disabled=${busy || !chosen.length}
        @click=${() => start({ action: "test-printers", account, printers: chosen })}>${busy ? "Testing…" : "Test selected"}</button>
    </div>
  </div>`;
}

function printerSummary({ model, online, state }: Printer) {
  return (
    [model, online === null ? null : online ? "Online" : "Offline", state].filter(Boolean).join(" · ") ||
    "Status unknown"
  );
}

function passedChecks(checks: Checks) {
  const passed: Passed[] = [];
  const links = new Set<string>();
  let ambiguous = false;
  for (const [printer, check] of checks) {
    if (check.status !== "passed") continue;
    const { id, organization_id, name } = printer;
    const { proof, local } = check;
    if (local) {
      if (links.has(local.id)) ambiguous = true;
      links.add(local.id);
    }
    passed.push({ id, organization_id, name, proof, ...(local && { local }) });
  }
  return { passed, ambiguous };
}

const outcomes = {
  passed: "Passed",
  offline: "Failed · Offline",
  unavailable: "Failed · Unavailable through Prusa Connect",
  already_added: "Already added",
};

function draft({ id, organization_id, name, proof, local }: Passed): Enrollment {
  return { id, organization_id, name, proof, location: null, ...(local && { local_id: local.id }) };
}

function tested(flow: Flow, checks: Checks, passed: Passed[], ambiguous: boolean) {
  const { account, discovery, review, busy, start, update } = flow;
  const failed = Array.from(checks).filter(([, { status }]) => status === "offline" || status === "unavailable");
  return html`<div class=${flowClass}>
    ${step("tested", `${passed.length} of ${printerCount(checks.size)} passed. Only printers that pass can be added.`)}
    ${Array.from(
      checks,
      ([printer, check]) => html`<div class=${rowClass}><span>
      ${printer.name}${small(`${outcomes[check.status]} · ${printer.organization_id ? `Organization · ${printer.organization_id}` : "Personal"}`)}
      ${check.status === "passed" && check.local ? html`<strong>Link to ${check.local.name}</strong>` : nothing}
    </span></div>`,
    )}
    ${ambiguous ? html`<p>Multiple printers match the same shared printer. Go back and test one at a time.</p>` : nothing}
    ${failed.length ? html`<p>Check that the printers are on and online in Prusa Connect, then retry. Nothing has been added yet.</p>` : nothing}
    <div class=${actionsClass}>
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => {
        // Keep previously attached printers unavailable when revising the selection.
        discovery.printers = discovery.printers.map((printer) =>
          checks.get(printer)?.status === "already_added" ? { ...printer, already_added: true } : printer,
        );
        update({ selected: new Set() });
      }}>Back</button>
      ${
        failed.length
          ? html`<button type="button" class="secondary" ?disabled=${busy}
        @click=${() => start({ action: "test-printers", account, printers: failed.map(([printer]) => printer) })}>
        ${busy ? "Testing…" : `Retry failed check${failed.length === 1 ? "" : "s"}`}
      </button>`
          : nothing
      }
      ${
        passed.length && !ambiguous
          ? html`<button type="button" ?disabled=${busy}
        @click=${() => update({ ...review, drafts: passed.map(draft) })}>Continue with ${printerCount(passed.length)}</button>`
          : nothing
      }
    </div>
  </div>`;
}

function names({ review, update }: Flow, drafts: Enrollment[], passed: Passed[]) {
  const invalid = drafts.some(({ name }) => !name.trim());
  const edit = (index: number, patch: Partial<Pick<Enrollment, "name" | "location">>) =>
    update({ ...review, drafts: drafts.map((item, i) => (i === index ? { ...item, ...patch } : item)) });
  return html`<form class=${`${flowClass} printers-connected-account-form`} @submit=${(e: Event) => {
    e.preventDefault();
    if (!invalid) update({ ...review, confirming: true });
  }}>
    ${step("names", `Choose private names and locations for ${printerCount(passed.length)}.`)}
    ${drafts.map((item, index) => {
      const local = passed[index]?.local;
      return html`<fieldset class=${flowClass}>
      <legend>${passed[index]?.name}${item.organization_id ? ` · Organization · ${item.organization_id}` : ""}</legend>
      ${local ? html`<strong>Link to ${local.name}</strong>` : nothing}
      <label class=${fieldClass}>Printer name<input required maxlength="256" .value=${item.name}
        @input=${(e: Event) => edit(index, { name: (e.currentTarget as HTMLInputElement).value })}></label>
      <label class=${fieldClass}>Location (optional)<input maxlength="80" .value=${item.location ?? ""}
        @input=${(e: Event) => edit(index, { location: (e.currentTarget as HTMLInputElement).value })}></label>
    </fieldset>`;
    })}
    <div class=${actionsClass}>
      <button type="button" class="secondary" @click=${() => {
        delete review.drafts;
        update({ ...review });
      }}>Back</button>
      <button type="submit" ?disabled=${invalid}>Review</button>
    </div>
  </form>`;
}

function wording(passed: Passed[]) {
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

function confirmation(flow: Flow, drafts: Enrollment[], passed: Passed[], checks: Checks) {
  const { account, review, update, start, busy, done } = flow;
  const copy = wording(passed);
  const printers = drafts.map((item) => ({ ...item, name: item.name.trim(), location: item.location?.trim() || null }));
  const skipped = Array.from(checks).filter(([, check]) => check.status !== "passed");
  return html`<div class=${flowClass}>
    ${review.added ? step("added", copy.done) : step("confirm", copy.prompt)}
    ${printers.map((item, index) => {
      const local = passed[index]?.local;
      return html`<div class=${rowClass}><span>${item.name}
        ${local ? small(`${review.added ? "Linked to" : "Link to"} ${local.name}`) : nothing}
        ${small(`${item.location ?? "No location"} · Through ${account.name}${item.organization_id ? ` · Organization · ${item.organization_id}` : ""}`)}
      </span></div>`;
    })}
    ${skipped.length ? html`<strong>Not added</strong>` : nothing}
    ${skipped.map(
      ([printer, check]) => html`<div class=${rowClass}>
      <span>${printer.name}${small(check.status === "already_added" ? "Already added" : "Check failed")}</span>
    </div>`,
    )}
    ${
      review.added
        ? html`<div class=${actionsClass}><a class="printers-connected-account-done" href=${done}>Done</a></div>`
        : html`
      ${
        passed.some(({ local }) => local)
          ? html`<p>Each linked printer keeps one card. The existing workshop setup
        stays unchanged. Your Prusa account and Connect camera stay private. Linking creates no new history.</p>`
          : html`<p>Only you see these printers through your connection. No other printers on ${account.name} will be added.</p>`
      }
      <div class=${actionsClass}>
        <button type="button" class="secondary" ?disabled=${busy} @click=${() => update({ ...review, confirming: false })}>Back</button>
        <button type="button" ?disabled=${busy} @click=${() => start({ action: "enroll", account, printers })}>
          ${busy ? copy.pending : copy.action}
        </button>
      </div>
    `
    }
  </div>`;
}

export function enrollment(flow: Flow) {
  const { checks, confirming, drafts } = flow.review;
  if (!checks) return selection(flow);
  const { passed, ambiguous } = passedChecks(checks);
  if (drafts && passed.length && !ambiguous) {
    return confirming ? confirmation(flow, drafts, passed, checks) : names(flow, drafts, passed);
  }
  return tested(flow, checks, passed, ambiguous);
}
