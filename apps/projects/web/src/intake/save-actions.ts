import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { Library } from "../screen/library";
import type { IntakeTransfer } from "./intake-transfer";
import { alert, button, intakeClass } from "./ui";

export function saveFeedback(save: IntakeTransfer, pending: string, refresh: () => void, label: string) {
  if (save.pending) return html`<p role="status">${pending}</p>`;
  const error = save.error;
  if (!error) return nothing;
  return html`${alert(error.code, error.message)}${save.pinned ? nothing : button(label, refresh, { secondary: true })}`;
}

interface Actions {
  readonly runtime: BrowserRuntime;
  readonly library: Library;
  readonly saved: (id: string) => void;
  readonly changed: boolean;
  readonly ready: boolean;
  readonly submit: () => void;
  readonly cancel: () => void;
}

export function saveActions(save: IntakeTransfer, actions: Actions) {
  const { runtime, library, saved, changed, ready, submit, cancel } = actions;
  const retry = save.retryLabel;
  return html`<div class=${intakeClass("actions")}>
    ${
      retry
        ? button(retry, () => save.retry(runtime, library.importScope, saved), { disabled: changed })
        : button("Save to Library", submit, { disabled: !ready })
    }
    ${button("Cancel", cancel, { secondary: true, disabled: save.pending })}
  </div>`;
}
