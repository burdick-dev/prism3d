import { html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { locationMaxLength } from "../local-api";
import { button, checked, field, formOf } from "../view";
import type { Checks, Connection, Discovery, Enrollment, Passed, Printer } from "./api";
import { count, draft, matches, outcomes, skippedReason, type Target, wording } from "./results";

export type Review =
  | { kind: "select"; selected: ReadonlySet<Printer> }
  | { kind: "tested"; checks: Checks }
  | { kind: "names" | "confirm" | "added"; checks: Checks; passed: Passed[]; drafts: Enrollment[] };
type Options = {
  id: string;
  account: Connection;
  discovery: Discovery;
  busy: boolean;
  route: string;
  target?: Target | undefined;
  update(review: Review | ((current: Review) => Review)): void;
  test(printers: Printer[], prior?: Checks): void;
  enroll(printers: Enrollment[]): void;
  close(): void;
  revise(checks: Checks): void;
};

function step(id: string, message: string) {
  return html`<p class="printers-editor-step" tabindex="-1" data-pe-focus=${id}>${message}</p>`;
}

function row(name: string, detail: string, link?: string) {
  return html`<div class="printers-editor-row"><span>${name}<small class="printers-editor-small">${detail}</small>
    ${link ? html`<strong class="printers-editor-small">${link}</strong>` : nothing}</span></div>`;
}

function groups(printers: Printer[]) {
  const grouped = new Map<string | null, Printer[]>();
  for (const printer of printers) {
    const group = grouped.get(printer.organization_id) ?? [];
    group.push(printer);
    grouped.set(printer.organization_id, group);
  }
  return grouped;
}

function summary({ model, online, state }: Printer) {
  return (
    [model, online === null ? null : online ? "Online" : "Offline", state].filter(Boolean).join(" · ") ||
    "Status unknown"
  );
}

function selection(review: Extract<Review, { kind: "select" }>, options: Options) {
  const { discovery, account, target, busy, close, test, update } = options;
  const { selected } = review;
  const available = discovery.printers.filter((printer) => !printer.already_added);
  const chosen = available.filter((printer) => selected.has(printer));
  const advice = target
    ? `Choose printers to test. Only a verified match for ${target.name} can be linked.`
    : "Choose the ones to add.";
  return html`${step("selection", `${count(discovery.printers.length)} found on ${account.name}. ${advice} Nothing changes until you confirm.${discovery.truncated ? " Partial list. Prusa returned more results than Prism3D can show." : ""}`)}
    ${row("Your connection", `${account.name} · No extra key needed`)}
    ${Array.from(groups(discovery.printers), ([organization, printers]) => {
      const label = organization === null ? "Personal" : `Organization · ${organization}`;
      return html`<div class="printers-editor-flow"><strong>${label}</strong><ul class="printers-editor-list" aria-label=${label}>
        ${repeat(
          printers,
          (printer) => printer.id,
          (printer) => html`<li>
          ${
            printer.already_added
              ? row(printer.name, "Already added")
              : html`<label class="printers-editor-row"><input class="printers-editor-check" type="checkbox" .checked=${selected.has(printer)}
            ?disabled=${busy} @change=${(event: Event) => {
              const selected = checked(event);
              update((current) => {
                if (current.kind !== "select") return current;
                const next = new Set(current.selected);
                if (selected) next.add(printer);
                else next.delete(printer);
                return { kind: "select", selected: next };
              });
            }}><span>${printer.name}<small class="printers-editor-small">${summary(printer)}</small></span></label>`
          }
        </li>`,
        )}
      </ul></div>`;
    })}
    <div class="printers-editor-actions">
      ${button("Cancel", close, busy)}
      ${button("Select all available", () => update({ kind: "select", selected: new Set(available) }), busy || !available.length)}
      ${button(busy ? "Testing…" : "Test selected", () => test(chosen), busy || !chosen.length, "primary")}
    </div>`;
}

function tested(checks: Checks, options: Options) {
  const { target, busy, update, test, revise } = options;
  const { reviewed, passed, ambiguous } = matches(checks, target);
  const failed = Array.from(reviewed).filter(([, { status }]) => status === "offline" || status === "unavailable");
  const text = target
    ? `${passed.length ? "Verified match" : "No match"} for ${target.name}.`
    : `${passed.length} of ${count(reviewed.size)} passed. Only printers that pass can be added.`;
  return html`${step("tested", text)}
    ${Array.from(reviewed, ([printer, check]) =>
      row(
        printer.name,
        `${outcomes[check.status]} · ${printer.organization_id ? `Organization · ${printer.organization_id}` : "Personal"}`,
        check.status === "passed" && check.local ? `Link to ${check.local.name}` : undefined,
      ),
    )}
    ${ambiguous ? html`<p class="printers-editor-hint">Multiple printers match the same shared printer. Go back and test one at a time.</p>` : nothing}
    ${failed.length ? html`<p class="printers-editor-hint">Check that the printers are on and online in Prusa Connect, then retry. Nothing has been added yet.</p>` : nothing}
    <div class="printers-editor-actions">
      ${button("Back", () => revise(checks), busy)}
      ${
        failed.length
          ? button(
              busy ? "Testing…" : `Retry failed check${failed.length === 1 ? "" : "s"}`,
              () =>
                test(
                  failed.map(([printer]) => printer),
                  checks,
                ),
              busy,
            )
          : nothing
      }
      ${
        passed.length && !ambiguous
          ? button(
              `Continue with ${count(passed.length)}`,
              () => update({ kind: "names", checks, passed, drafts: passed.map(draft) }),
              busy,
              "primary",
            )
          : nothing
      }
    </div>`;
}

type DraftReview = Extract<Review, { drafts: Enrollment[] }>;

function names(review: DraftReview, { id, update }: Options) {
  const { passed, drafts, checks } = review;
  const invalid = drafts.some(({ name }) => !name.trim());
  const edit = (index: number, patch: Partial<Pick<Enrollment, "name" | "location">>) =>
    update((current) =>
      current.kind === "names"
        ? { ...current, drafts: current.drafts.map((item, at) => (at === index ? { ...item, ...patch } : item)) }
        : current,
    );
  return html`<form class="printers-editor-flow" @submit=${(event: Event) => {
    if (formOf(event))
      update((current) =>
        current.kind === "names" && current.drafts.every(({ name }) => name.trim())
          ? { ...current, kind: "confirm" }
          : current,
      );
  }}>
    ${step("names", `Choose private names and locations for ${count(passed.length)}.`)}
    ${drafts.map(
      (item, index) => html`<fieldset class="printers-editor-identity">
      <legend class="printers-editor-legend">${passed[index]?.name}${item.organization_id ? ` · Organization · ${item.organization_id}` : ""}</legend>
      ${passed[index]?.local ? html`<strong>Link to ${passed[index]?.local?.name}</strong>` : nothing}
      ${field(`${id}-${index}`, {
        label: "Printer name",
        name: "name",
        required: true,
        maxlength: 256,
        value: item.name,
        input: ({ value }) => edit(index, { name: value }),
      })}
      ${field(`${id}-${index}`, {
        label: "Location (optional)",
        name: "location",
        maxlength: locationMaxLength,
        value: item.location ?? "",
        input: ({ value }) => edit(index, { location: value }),
      })}
    </fieldset>`,
    )}
    <div class="printers-editor-actions">${button("Back", () => update({ kind: "tested", checks }))}
      <button type="submit" class="printers-editor-button" ?disabled=${invalid}>Review</button>
    </div>
  </form>`;
}

function confirmation(review: DraftReview, { account, target, busy, route, update, enroll, close }: Options) {
  const { passed, checks } = review;
  const added = review.kind === "added";
  const printers = review.drafts.map((item) => ({
    ...item,
    name: item.name.trim(),
    location: item.location?.trim() || null,
  }));
  const { action, prompt, done, pending, linked } = wording(passed);
  const skipped = Array.from(matches(checks, target).reviewed).filter(([, check]) => check.status !== "passed");
  return html`${step(added ? "added" : "confirm", added ? done : prompt)}
    ${printers.map((item, index) =>
      row(
        item.name,
        `${item.location ?? "No location"} · Through ${account.name}${item.organization_id ? ` · Organization · ${item.organization_id}` : ""}`,
        passed[index]?.local ? `${added ? "Linked to" : "Link to"} ${passed[index]?.local?.name}` : undefined,
      ),
    )}
    ${skipped.length ? html`<strong>Not added</strong>` : nothing}
    ${skipped.map(([printer, check]) => row(printer.name, skippedReason(check.status)))}
    ${
      added
        ? html`<a class="printers-editor-button" href=${route} @click=${(event: MouseEvent) => {
            if (!event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
              event.preventDefault();
              close();
            }
          }}>Done</a>`
        : html`
      <p class="printers-editor-hint">${
        linked
          ? "Each linked printer keeps one card. The existing workshop setup stays unchanged. Your Prusa account and Connect camera stay private. Linking creates no new history."
          : `Only you see these printers through your connection. No other printers on ${account.name} will be added.`
      }</p>
      <div class="printers-editor-actions">${button("Back", () => update({ ...review, kind: "names" }), busy)}
        ${button(busy ? pending : action, () => enroll(printers), busy, "primary")}
      </div>`
    }`;
}

export function reviewPrinters(review: Review, options: Options) {
  if (review.kind === "select") return selection(review, options);
  if (review.kind === "tested") return tested(review.checks, options);
  return review.kind === "names" ? names(review, options) : confirmation(review, options);
}
