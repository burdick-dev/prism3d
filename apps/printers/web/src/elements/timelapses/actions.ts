import type { BrowserRuntime, Session } from "@prism3d/shared/runtime";
import { html } from "lit";
import { type Change, type ChangeOutcome, changeLibrary } from "./api";
import { banner, button } from "./controls";
import { activeRender, type Clip, type Library, type Render } from "./library";

type Action = Change["type"];
type WriteState = { readonly status: "pending" | "failed" };

function actionKey(type: Action, clip: Clip) {
  return JSON.stringify([type, clip.id, clip.revision, clip.state, type === "cancel" ? clip.render?.id : undefined]);
}

export interface ActionContext {
  readonly runtime: BrowserRuntime;
  readonly session: Session | null;
  readonly redraw: () => void;
}

export class ClipActions {
  private readonly writes = new Map<string, WriteState>();

  constructor(private readonly context: ActionContext) {}

  reset() {
    this.writes.clear();
  }

  prune(library: Library) {
    const valid = new Set<string>();
    for (const clip of library.clips) {
      if (clip.state === "review") valid.add(actionKey("attach", clip));
      if (clip.state === "failed") valid.add(actionKey("retry", clip));
      if (clip.state === "ready") valid.add(actionKey("render", clip));
      if (activeRender(clip)) valid.add(actionKey("cancel", clip));
      if (canDelete(clip)) valid.add(actionKey("delete", clip));
    }
    for (const key of this.writes.keys()) {
      if (!valid.has(key)) this.writes.delete(key);
    }
  }

  state(type: Action, clip: Clip) {
    return this.writes.get(actionKey(type, clip))?.status;
  }

  clear(type: Action, clip: Clip) {
    const key = actionKey(type, clip);
    if (this.writes.get(key)?.status === "failed") this.writes.delete(key);
  }

  async run(change: Change, done?: (outcome: "saved" | "conflict") => void) {
    const { runtime, session, redraw } = this.context;
    const key = actionKey(change.type, change.clip);
    const writes = this.writes;
    if (writes.get(key)?.status === "pending" || runtime.session !== session) return;
    const pending: WriteState = { status: "pending" };
    writes.set(key, pending);
    redraw();
    try {
      const result = await runtime.mutate(changeLibrary, change);
      if (runtime.session !== session || writes.get(key) !== pending) return;
      this.completed(key, change.type, result.status, done);
    } catch {
      if (runtime.session === session && writes.get(key) === pending) writes.set(key, { status: "failed" });
    } finally {
      redraw();
    }
  }

  private completed(
    key: string,
    type: Action,
    status: ChangeOutcome["status"],
    done?: (outcome: "saved" | "conflict") => void,
  ) {
    // Only the editor has a specific conflict transition; other actions can be retried.
    if (status === "failed" || (status === "conflict" && type !== "render")) {
      this.writes.set(key, { status: "failed" });
      return;
    }
    this.writes.delete(key);
    if (status === "saved" || status === "conflict") done?.(status);
  }
}

export function canDelete(clip: Clip) {
  return clip.state === "review" || clip.state === "failed" || (clip.state === "ready" && !activeRender(clip));
}

export function noFrames(clip: Clip) {
  return clip.kind === "layers" && !clip.layers;
}

export function failure(error: string | null) {
  // Older imports can carry a protocol code rather than a message.
  return error?.includes(" ") ? error : null;
}

export function progress(clip: Clip, render: Render | undefined, actions: ClipActions, close?: () => void) {
  const busy = actions.state("cancel", clip) === "pending";
  return html`<div class="printers-timelapses-progress">
    <strong>${!render || render.state === "queued" ? "Queued" : "Rendering in the background"} · ${render?.progress ?? 0}%</strong>
    <progress class="printers-timelapses-progress-meter" aria-label=${`Rendering ${clip.name}`} value=${render?.progress ?? 0} max="100"></progress>
    <p class="printers-timelapses-muted">Canceling keeps the original.</p>
    ${
      actions.state("cancel", clip) === "failed"
        ? banner("Could not cancel the render. Check its progress and try again.", "cancel_failed")
        : null
    }
    <div class="printers-timelapses-actions">
      ${button(
        "Cancel render",
        () => {
          if (render) {
            void actions.run({ type: "cancel", clip, renderId: render.id }, (result) => {
              if (result === "saved") close?.();
            });
          }
        },
        { disabled: busy || !render, kind: "secondary" },
      )}
      ${close ? button("Gallery", close, { disabled: busy }) : null}
    </div>
  </div>`;
}
