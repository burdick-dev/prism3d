import { html, nothing } from "lit";
import type { Policy, Rule, Transition } from "./api";
import {
  action,
  back,
  card,
  check,
  editor,
  field,
  type Problem,
  radio,
  row,
  type Screen,
  type View,
  value,
} from "./controls";
import { allowed, defaults, name, picker, unavailable } from "./placement";
import { ageInput, gibInput, parseAge, parseGib } from "./units";

function describe(view: View, rule: Rule) {
  const first = name(view, rule.initial_id);
  const next = rule.transition;
  if (!next) return `${first} · No automatic transition`;
  const target = name(view, next.destination_id);
  if (next.trigger === "available_bytes") {
    return `${first}, then ${target} at or below ${gibInput(next.value)} GiB remaining at the source`;
  }
  const { amount, unit } = ageInput(next.value);
  return `${first}, then ${target} after ${amount} ${unit}`;
}

function edit(view: View, policy?: Policy): Screen {
  const suggestion = view.data.suggestion?.id;
  const initial_id = suggestion && allowed(view, suggestion) ? suggestion : "";
  return {
    kind: "edit",
    policy,
    initial: policy?.initial_id ?? initial_id,
    target: policy?.transition?.destination_id ?? "",
    draft: policy ?? { name: "", initial_id, transition: null },
    trigger: policy?.transition?.trigger ?? "none",
  };
}

export function policies(view: View) {
  const { policies } = view.data;
  return card(
    "Storage policies",
    html`
    <p>Only the owning app can approve a move. A default applies to new content only.</p>
    ${policies.map((policy) => row(view, `policy:${policy.id}`, policy.name, describe(view, policy), { kind: "policy", policy }))}
    ${defaults(view)}
    <div class="settings-page-storage-actions">
      ${action(view, "New policy", edit(view), true)}
      ${action(view, "Move status", { kind: "moves" })}
    </div>`,
    false,
  );
}

const approval = html`<p data-impact="approval">Saving the rule cannot move data. It invalidates prior approvals.
  Existing assignments require fresh approval in the owning app.</p>`;

function impact(view: View) {
  return card(
    "Existing content",
    html`
    ${view.data.projects ? html`<p>Only a project writer can preview and approve a whole project in Library.</p>` : nothing}
    <p>Only eligible finalized content can move. Active recordings stay in place. Moving is not a backup or a deletion rule.</p>`,
    false,
  );
}

export function policyDetail(view: View, policy: Policy) {
  return html`
    ${card(
      policy.name,
      html`
      <p>Saved policy · ${describe(view, policy)}</p>
      ${approval}
      ${unavailable(view)}
      <div class="settings-page-storage-actions">
        ${action(view, "Edit policy", edit(view, policy), true)}
        ${action(view, "Remove policy", { kind: "remove-policy", policy })}
        ${back(view, "Destinations")}
      </div>`,
    )}
    ${impact(view)}`;
}

type Edit = Extract<Screen, { kind: "edit" }>;

function triggerFields(view: View, page: Edit) {
  const { draft, trigger } = page;
  if (trigger === "none") return html`<p>No automatic transition. Existing files stay where they are.</p>`;
  const previous = draft.transition;
  const age = previous?.trigger === "age_seconds" ? ageInput(previous.value) : undefined;
  const budget = previous?.trigger === "available_bytes" ? gibInput(previous.value) : "";
  const ageLabel = age?.unit === "seconds" ? "At least this many seconds old" : "At least this many days old";
  return html`
    ${picker(view, "Move to", "target", page.target, (id) => {
      page.target = id;
    })}
    ${
      trigger === "age_seconds"
        ? html`
      ${field(ageLabel, "age", age?.amount)}
      <p>Age starts at finalization${view.data.projects ? ", or the newest retained save for a project" : ""}.</p>`
        : html`${field("Source budget at or below (GiB)", "budget", budget)}
        <p>This uses remaining admission budget, not physical free space or the warning.</p>`
    }`;
}

function nextTransition(page: Edit, form: FormData): Transition | Problem | null {
  const { trigger, draft } = page;
  if (trigger === "none") return null;
  const destination_id = value(form, "target");
  const existing = draft.transition;
  const seconds = existing?.trigger === "age_seconds" && ageInput(existing.value).unit === "seconds";
  const age = trigger === "age_seconds";
  const amount = age ? parseAge(value(form, "age"), seconds) : parseGib(value(form, "budget"));
  if (amount === undefined) {
    return {
      code: "threshold",
      field: age ? "age" : "budget",
      message: age ? "Enter a valid age in the units shown." : "Enter a GiB amount that converts to whole bytes.",
    };
  }
  return { destination_id, trigger, value: amount };
}

function review(view: View, page: Edit, form: FormData): Problem | undefined {
  const initial_id = value(form, "initial");
  const target = value(form, "target");
  if (!allowed(view, initial_id))
    return { code: "initial", field: "initial", message: "Choose an available destination." };
  if (page.trigger !== "none" && (!allowed(view, target) || target === initial_id)) {
    return { code: "target", field: "target", message: "Choose a different available destination." };
  }
  const transition = nextTransition(page, form);
  if (transition && "code" in transition) return transition;
  page.draft = { name: value(form, "name"), initial_id, transition };
  view.open({ kind: "review", policy: page.policy, draft: page.draft }, "submit");
  return undefined;
}

export function editPolicy(view: View, page: Edit) {
  const choose = (trigger: Edit["trigger"]) => {
    page.trigger = trigger;
    view.update();
  };
  const fields = html`
    ${field("Name", "name", page.draft.name)}
    ${picker(view, "Initial destination", "initial", page.initial, (id) => {
      page.initial = id;
    })}
    <div role="radiogroup" aria-label="Transition" class="settings-page-storage-actions">
      ${radio("trigger", "None", page.trigger === "none", () => choose("none"))}
      ${radio("trigger", "Age", page.trigger === "age_seconds", () => choose("age_seconds"))}
      ${radio("trigger", "Remaining space", page.trigger === "available_bytes", () => choose("available_bytes"))}
    </div>
    ${triggerFields(view, page)}
    ${unavailable(view)}`;
  return card(
    page.policy ? "Edit policy" : "New policy",
    editor(view, fields, "Review policy", (form) => review(view, page, form)),
  );
}

export function reviewPolicy(view: View, { policy, draft }: Extract<Screen, { kind: "review" }>) {
  const ready =
    allowed(view, draft.initial_id) && (!draft.transition || allowed(view, draft.transition.destination_id));
  return html`
    ${card(
      "Review policy",
      html`
      ${policy ? html`<p>Current: ${policy.name} · ${describe(view, policy)}</p>` : nothing}
      <p>Proposed: ${draft.name} · ${describe(view, draft)}</p>
      ${approval}
      ${ready ? nothing : html`<p role="alert" data-code="unavailable">Restore the unavailable destination before saving.</p>`}
      <div class="settings-page-storage-actions">
        <button type="button" data-action="primary" ?disabled=${view.busy || !ready}
          @click=${() => view.save({ action: "save_policy", ...draft, id: policy?.id ?? null, revision: policy?.revision ?? null })}>
          Save policy
        </button>
        ${ready ? nothing : check(view)}
        ${back(view, "Back")}
      </div>`,
    )}
    ${impact(view)}`;
}
