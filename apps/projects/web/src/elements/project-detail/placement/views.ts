import { html, nothing } from "lit";
import { savedDate } from "../ui";
import type { Assessment, Policy, Status } from "./api";

export interface Page {
  state: string;
  title: string;
  content: unknown;
  actions: unknown;
}

export function button(label: string, click: () => void, secondary = false) {
  return html`<button type="button" data-action=${secondary ? "secondary" : "primary"} @click=${click}>${label}</button>`;
}

function tile(label: string, detail: unknown) {
  return html`<div class="projects-project-detail-placement-tile">
    <strong class="projects-project-detail-placement-label">${label}</strong><span>${detail}</span></div>`;
}

function bytes(value: string) {
  const size = BigInt(value);
  const gib = 1n << 30n;
  return size > 0n && size % gib === 0n ? `${size / gib} GiB` : `${size.toLocaleString()} bytes`;
}

function condition(policy: Policy) {
  const transition = policy.transition;
  if (!transition) return "No automatic move";
  if (transition.trigger === "available_bytes_at_most")
    return `${bytes(transition.value)} or less remaining at the source`;
  const ns = BigInt(transition.value);
  const second = 1_000_000_000n;
  const day = 86_400n * second;
  if (ns % day === 0n) return `At least ${ns / day} days old`;
  return ns % second === 0n ? `At least ${ns / second} seconds old` : `At least ${ns} nanoseconds old`;
}

export function choices(status: Status, preview: (policy: Policy) => void, cancel: () => void): Page {
  return {
    state: "choose",
    title: "Choose a policy",
    content: html`<p>Choose a rule for the whole project, not individual files.</p>
      ${!status.policies.length ? html`<p role="status">No policies start at this location. Ask an Admin to set up a rule.</p>` : nothing}
      ${status.policies.map((rule) => {
        const destination = rule.transition?.destination;
        const available = status.current.available && destination?.available !== false;
        return html`<button type="button" class="projects-project-detail-placement-tile" ?disabled=${!available}
            @click=${() => preview(rule)}>
          <strong class="projects-project-detail-placement-label">${rule.name} ${available ? "›" : "· Unavailable"}</strong>
          <span>${status.current.name}${destination ? ` to ${destination.name}` : ""} · ${condition(rule)}</span>
        </button>`;
      })}`,
    actions: button("Cancel", cancel, true),
  };
}

const reasons = {
  capacity: "Not enough remaining admission budget for the whole project.",
  unavailable: "This location cannot be reached.",
  unverified: "The location or its contents could not be verified.",
  changed: "The saved placement changed.",
};

export function reviewPage(data: Assessment, approve: (token: string) => void, cancel: () => void): Page {
  const { current, rule, latest_save, impact, review } = data;
  const destination = rule.transition?.destination;
  const route = destination ? `${current.name} → ${destination.name}` : current.name;
  const summary = tile(
    route,
    html`${rule.name} · Version ${rule.revision} · ${condition(rule)}
    · Latest retained save <time datetime=${latest_save}>${savedDate.format(new Date(latest_save))}</time>`,
  );
  if (impact.kind === "blocked") {
    const blocked = current.id === impact.location_id ? current.name : destination?.name;
    return {
      state: "blocked",
      title: "Placement blocked",
      content: html`${summary}<p role="alert" data-error=${impact.reason}>${blocked} · ${reasons[impact.reason]}
        Check storage and review again. This preview did not change your assignment.</p>`,
      actions: button("Back to placement", cancel),
    };
  }
  const estimate =
    impact.kind === "would_move"
      ? html`<span role="status" data-versions=${impact.versions} data-bytes=${impact.charge_bytes}>
        ${impact.versions} distinct stored versions · Estimated charge ${bytes(impact.charge_bytes)}</span>`
      : destination
        ? "Not due yet. After approval this project can move when the condition is met."
        : "This policy keeps the project here.";
  return {
    state: impact.kind,
    title: impact.kind === "would_move" ? "Would move" : "Stay here",
    content: html`${summary}${tile("Whole project", estimate)}
      <p>Includes all retained revisions and originals. Shared parts count once for this estimate. No space is reserved yet.</p>
      <p>Approval applies this rule to the whole project. It does not permit deletion or change access.</p>`,
    actions: html`${review && button("Approve placement", () => approve(review))}${button("Cancel", cancel, true)}`,
  };
}

function sameAssignment(selected: NonNullable<Status["assignment"]>, receipt: NonNullable<Status["receipt"]>) {
  const saved = receipt.assignment;
  return (
    selected.operation === saved.operation &&
    selected.policy_id === saved.policy_id &&
    selected.policy_revision === saved.policy_revision
  );
}

function outcome({ assignment, receipt, current }: Status) {
  if (!assignment) return receipt ? "interrupted" : "none";
  if (!receipt || !sameAssignment(assignment, receipt)) return "unconfirmed";
  if (receipt.stale) return "stale";
  if (receipt.switched) return current.available ? "switched" : "outage";
  return pending(receipt);
}

function pending(receipt: NonNullable<Status["receipt"]>) {
  if (receipt.blocked_step) return receipt.destination ? "incomplete" : "blocked";
  return receipt.destination ? "admitted" : "approved";
}

const messages = {
  none: [
    "Project placement",
    "Only a project writer can approve placement. Workshop defaults never move existing work.",
  ],
  approved: [
    "Placement approved",
    "Not switched. The project stays at its current location until the rule applies and verification succeeds.",
  ],
  admitted: [
    "Move in progress",
    "Copy admitted, not switched. The source remains authoritative until verification and the switch finish.",
  ],
  switched: [
    "Project moved",
    "The switch was committed. Only the new location is active. No source deletion was authorized.",
  ],
  outage: [
    "Moved location unavailable",
    "The switch was committed. Restore the destination. Do not read an older source copy, reroute writes or repeat the move.",
  ],
  stale: [
    "Placement changed",
    "The project, access, holds, binding or policy changed. Review the whole project again before approving.",
  ],
  blocked: [
    "Move blocked",
    "The project has not switched. Check access, the project selection, both locations and the remaining storage budget.",
  ],
  incomplete: [
    "Copy incomplete",
    "The source remains active. Restore the expected destination, integrity and capacity. Check this operation again; do not start a second copy.",
  ],
  unconfirmed: [
    "Approval not confirmed",
    "Storage has an assignment but Projects has no matching receipt. Nothing can move under this assignment. Withdraw it or review again only if you still want this move.",
  ],
  interrupted: [
    "Withdrawal interrupted",
    "Storage no longer has this assignment. Retry only this withdrawal to release the project’s holds.",
  ],
} as const;

interface Controls {
  choose: () => void;
  check: () => void;
  withdraw: (operation: string) => void;
  close: () => void;
}

function nextLocation(receipt: Status["receipt"], policy?: Policy) {
  const destination = receipt?.destination ?? policy?.transition?.destination;
  if (!destination || receipt?.switched) return nothing;
  return tile(
    receipt?.destination ? "Admitted destination" : "Next destination",
    destination.name + (destination.available ? "" : " · Unavailable"),
  );
}

function statusSummary({ current, assignment, policies, receipt }: Status) {
  const observed = assignment ?? receipt?.assignment;
  const location = tile("Current location", current.name + (current.available ? "" : " · Unavailable"));
  if (!observed) return html`${location}${tile("Policy", "No assignment")}`;
  const policy = policies.find((p) => p.id === observed.policy_id && p.revision === observed.policy_revision);
  const name = policy?.name ?? receipt?.policy_name ?? observed.policy_id;
  return html`${location}
      ${tile("Policy", html`${name} · Version ${observed.policy_revision}${policy ? ` · ${condition(policy)}` : nothing}`)}
      ${tile("Operation", observed.operation)}
      ${nextLocation(receipt, policy)}
      ${receipt?.blocked_step ? html`<p role="alert" data-error=${receipt.blocked_step}>Blocked at ${receipt.blocked_step}.</p>` : nothing}`;
}

type State = ReturnType<typeof outcome>;

function withdrawal(status: Status, state: State, controls: Controls) {
  const observed = status.assignment ?? status.receipt?.assignment;
  const retry = state === "interrupted";
  if (!observed || state === "outage" || state === "switched") return nothing;
  return button(retry ? "Retry withdrawal" : "Withdraw approval", () => controls.withdraw(observed.operation), !retry);
}

export function statusPage(status: Status, controls: Controls): Page {
  const state = outcome(status);
  const [title, note] = messages[state];
  const choose = ["none", "unconfirmed", "stale", "switched"].includes(state);
  // A receipt for an older operation cannot describe the newly selected rule.
  const summary = state === "unconfirmed" ? { ...status, receipt: null } : status;
  return {
    state,
    title,
    content: html`${statusSummary(summary)}<p>${note}</p>`,
    actions: html`
      ${choose ? button(state === "none" || state === "switched" ? "Choose policy" : "Review again", controls.choose) : nothing}
      ${state !== "none" ? button("Check status", controls.check, choose || state === "interrupted") : nothing}
      ${withdrawal(status, state, controls)}
      ${button("Back to project", controls.close, true)}`,
  };
}
