import { type BrowserRuntime, RuntimeError } from "@prism3d/shared/runtime";
import { newId } from "../screen/id";
import type { ImportContext, ReturnPoint } from "../screen/navigation";
import { designMutation } from "./api";
import { Editor } from "./editor";
import type { DesignId, DesignQueue, DesignWrite } from "./model";
import { DesignNavigation, type Screen } from "./navigation";

type Next = (id: DesignId) => Screen;

interface Completion {
  readonly editor: Editor;
  readonly scope: string;
  readonly screen: Screen | undefined;
  readonly focus: string | undefined;
}

interface Effects {
  readonly render: () => void;
  readonly verify: () => void;
  readonly signIn: () => void;
}

// The only retained state is a private visit and its unsaved controls. Queue
// and Library data used for rendering or writes must come from a verified read.
export class DesignSession {
  token = newId();
  check = 0;
  editor: Editor | undefined;
  scope: DesignQueue["scope"] | undefined;
  navigation: DesignNavigation | undefined;
  private completion: Completion | undefined;
  private trustedArrival = true;

  constructor(
    private readonly page: Document,
    private readonly effects: Effects,
  ) {}

  reset(replaceProfile: boolean) {
    this.token = newId();
    this.check = 0;
    this.dropVisit(replaceProfile);
  }

  private dropVisit(replaceProfile: boolean) {
    this.editor = undefined;
    this.scope = undefined;
    this.navigation = undefined;
    this.completion = undefined;
    if (replaceProfile) this.trustedArrival = false;
  }

  accept(queue: DesignQueue, point: ReturnPoint | undefined, context: ImportContext | undefined) {
    if (this.scope !== undefined && this.scope !== queue.scope) this.dropVisit(true);
    this.scope = queue.scope;
    const view = this.page.defaultView;
    if (!this.navigation && view) {
      this.navigation = new DesignNavigation(
        this.page,
        view,
        queue.items,
        this.trustedArrival ? point : undefined,
        this.trustedArrival ? context?.bookmark : undefined,
      );
    }
    const done = this.completion;
    this.completion = undefined;
    if (done && done.editor === this.editor && done.scope === queue.scope) {
      if (done.screen) this.show(done.screen, queue, done.focus);
      else done.editor.write = { status: "idle" };
    }
    this.syncEditor(queue);
  }

  show(screen: Screen, queue: DesignQueue, focus?: string) {
    const id = focus ? this.id(focus) : undefined;
    if (this.navigation?.show(screen, id)) this.replaceEditor(queue);
  }

  pop(queue?: DesignQueue) {
    if (!this.navigation?.pop()) return;
    this.replaceEditor(queue);
    if (this.navigation.screen.kind === "detail") this.effects.verify();
  }

  id(key: string) {
    return `design-${this.token}-${key}`;
  }

  async save(runtime: BrowserRuntime, queue: DesignQueue, change: DesignWrite, next?: Next, focus?: string) {
    const editor = this.editor;
    if (!editor || editor.write.status === "saving" || editor.stale(queue)) return;
    const session = runtime.session;
    editor.write = { status: "saving" };
    this.effects.render();
    try {
      const outcome = await runtime.mutate(designMutation, { queue, change });
      if (this.editor !== editor || runtime.session !== session) return;
      if (outcome.status === "saved") {
        this.completion = { editor, scope: queue.scope, screen: next?.(outcome.id), focus };
        this.effects.verify();
        return;
      }
      editor.refuse(outcome.error, change);
      if (outcome.error.status === 401) this.effects.signIn();
      if (needsCheck(outcome.error.status, change)) this.effects.verify();
    } catch (error) {
      if (this.editor !== editor || runtime.session !== session || error instanceof RuntimeError) return;
      editor.refuse(new Error("Could not confirm the response. Reload My Designs before trying again."), change);
    }
    this.effects.render();
  }

  private replaceEditor(queue?: DesignQueue) {
    this.editor = undefined;
    this.completion = undefined;
    if (queue) this.syncEditor(queue);
    this.effects.render();
  }

  private syncEditor(queue: DesignQueue) {
    const screen = this.navigation?.screen;
    if (screen && !this.editor) this.editor = new Editor(screen, queue);
  }
}

function needsCheck(status: number, change: DesignWrite) {
  return status === 401 || status === 412 || (status === 409 && "action" in change && change.action === "edit");
}
