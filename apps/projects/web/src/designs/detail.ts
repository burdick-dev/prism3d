import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { projectLink } from "../screen/navigation";
import { type Design, type DesignId, priorities, stages, statuses } from "./model";
import { denied, type ResolvedReference } from "./references";
import { button, guidance, header, type ItemView, notice, panels } from "./view";

type CheckedReference = ReadValue<ResolvedReference> | undefined;

interface DetailView extends ItemView {
  readonly reference: CheckedReference;
  readonly retry: () => void;
}

export function readFailure(retry: () => void) {
  return html`${notice("Could not check this Library reference.", "reference-read")}
    ${button("Try again", retry, { tone: "secondary" })}`;
}

export function selection(value: ResolvedReference) {
  return html`<section class="projects-my-designs-fact" aria-label="Selection">
    <span class="projects-my-designs-label">${value.label}</span><p class="projects-my-designs-copy">${value.selection}</p>
  </section>`;
}

function missing() {
  return html`<h2 class="projects-my-designs-heading">Reference unavailable</h2>
    <p class="projects-my-designs-copy">This reference is no longer available. Your private notes are still here.</p>`;
}

function linkedTarget(item: Design, reference: CheckedReference, retry: () => void) {
  if (!item.target)
    return html`<h2 class="projects-my-designs-heading">${item.details.source_url ? "Saved link" : "Personal design"}</h2>`;
  if ("unavailable" in item.target) return missing();
  if (reference?.status === "failed") return denied(reference.error) ? missing() : readFailure(retry);
  if (reference?.status !== "ready") return html`<p role="status">Checking reference…</p>`;
  const { data } = reference;
  return html`<h2 class="projects-my-designs-heading">${data.title}</h2>
    ${selection(data)}
    ${projectLink(data.href, "Open project", { className: "projects-my-designs-open", returnKey: `design:${item.id}` })}`;
}

function savedAddress(url: Design["details"]["source_url"]) {
  // This stays text even for a valid URL. It is not a Library navigation context.
  return url
    ? html`<p class="projects-my-designs-fact"><span class="projects-my-designs-label">Saved address</span>${url}</p>`
    : nothing;
}

export function detail(view: DetailView) {
  const { item, actions, reference, retry } = view;
  const { id, details, target } = item;
  const personal = html`<section class="projects-my-designs-panel">
    <p class="projects-my-designs-label">My Designs · ${statuses[item.status]}</p>
    ${linkedTarget(item, reference, retry)}
    ${savedAddress(details.source_url)}
    <div class="projects-my-designs-fact projects-my-designs-note">
      <span class="projects-my-designs-label">Your note</span>${details.notes ?? "No note yet"}
    </div>
    <div class="projects-my-designs-actions">
      ${button("Edit details", () => actions.show({ kind: "edit", id }), { id: actions.id("edit-design") })}
      ${button(target ? "Change reference" : "Link to Library", () => actions.show({ kind: "relink", id }), {
        id: actions.id("link-design"),
        tone: "secondary",
      })}
      ${target ? button("Detach reference", () => actions.save({ action: "link", id, target: null }), { tone: "secondary" }) : nothing}
    </div>
  </section>`;
  return html`${header(details.title)}${panels(personal, nextStep(view))}`;
}

function nextStep(view: DetailView) {
  const { item, actions, reference } = view;
  const edit = () => actions.show({ kind: "edit", id: item.id });
  return html`<section class="projects-my-designs-panel">
    <p class="projects-my-designs-label">Private details</p><h2 class="projects-my-designs-heading">Your next step</h2>
    ${personalFields(view, edit)}
    <div class="projects-my-designs-actions">
      ${lifecycle(view, reference?.status === "ready")}
      ${button("Remove", () => actions.show({ kind: "remove", id: item.id }), { id: actions.id("remove"), tone: "danger" })}
    </div>
    ${button("Back to My Designs", () => actions.show({ kind: "list" }), { tone: "secondary" })}
  </section>`;
}

function personalFields({ item: { details }, actions }: ItemView, edit: () => void) {
  const fields = [
    ["edit-stage", "Stage", stages[details.stage]],
    ["edit-priority", "Priority", priorities[details.priority]],
    ["edit-printer", "Printer type", details.printer_type ?? "Any compatible printer"],
    ["edit-material", "Material", details.material ?? "No material preference"],
  ] as const;
  return fields.map(
    ([key, label, value]) => html`<button type="button" id=${actions.id(key)}
    class="projects-my-designs-fact projects-my-designs-fact-button" @click=${edit}>
    <span class="projects-my-designs-label">${label}</span>${value}</button>`,
  );
}

function lifecycle({ item, actions }: ItemView, verified: boolean) {
  const { id, status } = item;
  if (status === "active") {
    return html`${button("Set aside", () => actions.show({ kind: "set_aside", id }), { id: actions.id("set_aside"), tone: "secondary" })}
      ${button("Complete", () => actions.show({ kind: "complete", id }), { id: actions.id("complete"), tone: "secondary" })}`;
  }
  if (item.target && !verified) return nothing;
  const action = status === "completed" ? "reopen" : "resume";
  return button(status === "completed" ? "Reopen" : "Resume", () => actions.save({ action, id }, backToList));
}

export function backToList(_id: DesignId) {
  return { kind: "list" } as const;
}

export function linked({ item, actions, reference, retry }: DetailView) {
  return html`${header("Linked to My Designs")}${panels(
    html`<section class="projects-my-designs-panel">
      <p class="projects-my-designs-label">My Designs · Linked</p>
      <h2 class="projects-my-designs-heading">${item.details.title}</h2>
      <p class="projects-my-designs-copy">Your notes, priority and progress are private. No files were copied.</p>
      ${linkedTarget(item, reference, retry)}
      ${button("My Designs", () => actions.show({ kind: "list" }))}
    </section>`,
    guidance(
      "Private reference",
      "Other profiles don’t inherit your link. Access is checked again every time you resume.",
    ),
  )}`;
}
