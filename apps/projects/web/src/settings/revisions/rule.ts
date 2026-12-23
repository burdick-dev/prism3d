import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { alert, status } from "./controls";
import { fields } from "./fields";
import { type FileKind, type Policy, policyProblem, type Snapshot, type Target } from "./policy";

interface Draft {
  readonly snapshot: Snapshot;
  readonly policy: Policy;
}

export type EditState =
  | { readonly status: "clean" | "saved" | "reset" | "denied" }
  | { readonly status: "edited" | "saving" | "invalid" | "unconfirmed" | "stale"; readonly draft: Draft }
  | { readonly status: "reloading"; readonly revision: string };

export function controlsLocked(state: EditState) {
  return state.status === "saving" || state.status === "stale";
}

export function currentRule(snapshot: Snapshot, state: EditState, kind: FileKind, scope: Target["scope"]) {
  // A draft must never advance to a revision it didn't start from. The shared cache
  // can be refreshed by other editors, including a save from a now-closed editor.
  const base = "draft" in state ? state.draft.snapshot : snapshot;
  const entry = base.policies[kind];
  const policy = "draft" in state ? state.draft.policy : entry.policy;
  return {
    draft: { snapshot: base, policy },
    source: entry.source,
    inherited: scope !== entry.source,
    problem: policyProblem(policy),
  };
}

interface RuleControls {
  readonly panelId: string;
  readonly scope: Target["scope"];
  readonly rule: ReturnType<typeof currentRule>;
  readonly disabled: boolean;
  readonly edit: (policy: Policy) => void;
  readonly reset: () => void;
}

export function ruleEditor({ panelId, scope, rule, disabled, edit, reset }: RuleControls) {
  const { inherited, source, draft, problem } = rule;
  const sourceName = source === "location" ? "this project's current storage location" : `${source} settings`;
  return html`
    <p class="projects-settings-revision-note" role="status" aria-label="Policy source" data-source=${source}>
      ${
        inherited
          ? `Inherited from ${sourceName}. Save to override for this ${scope}.`
          : `Set for this ${scope}. Reset to inherit all settings for this file kind.`
      }
    </p>
    ${fields(draft.policy, panelId, disabled, edit)}
    <div class="projects-settings-revision-actions">
      <button class="projects-settings-revision-button" type="submit" ?disabled=${disabled || !!problem}>Save policy</button>
      <button class="projects-settings-revision-button projects-settings-revision-secondary" type="button"
        ?disabled=${disabled || inherited} @click=${reset}>Reset policy</button>
    </div>
  `;
}

export function awaitingReload(state: EditState, value: ReadValue<Snapshot> | undefined) {
  return state.status === "reloading" && value?.status === "ready" && value.data.revision === state.revision;
}

export function feedback(
  state: EditState,
  value: ReadValue<Snapshot> | undefined,
  hasAnswer: boolean,
  reload: () => void,
  problem: ReturnType<typeof policyProblem>,
) {
  if (state.status === "saving") return status("saving", "Saving policy…");
  if (state.status === "stale") {
    return reloadNotice(
      "stale",
      "Revision policies changed. Reload to discard edits and review the latest settings.",
      reload,
    );
  }
  if (state.status === "denied")
    return reloadNotice("denied", "You can no longer edit these revision policies.", reload);
  if (!value || value.status === "loading" || awaitingReload(state, value)) {
    return status("loading", "Loading revision policies…");
  }
  if (value.status === "failed") {
    return reloadNotice(
      "load_failed",
      hasAnswer
        ? "Could not refresh revision policies. The displayed settings may be out of date."
        : "Could not load revision policies.",
      reload,
    );
  }
  if (value.status !== "ready") return nothing;
  if (state.status === "saved") return status("saved", "Policy saved.");
  if (state.status === "reset") return status("reset", "Policy reset.");
  if (state.status === "invalid") return alert("invalid", "Check the policy values and try again.");
  if (state.status === "unconfirmed") return alert("unconfirmed", "Could not confirm the policy change. Try again.");
  return problem ? alert(problem.code, problem.message) : nothing;
}

function reloadNotice(code: string, message: string, reload: () => void) {
  return html`<div class="projects-settings-revision-actions">
    ${alert(code, message)}
    <button class="projects-settings-revision-button projects-settings-revision-secondary" type="button" @click=${reload}>
      Reload policies
    </button>
  </div>`;
}
