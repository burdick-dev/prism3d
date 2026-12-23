import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { DesignError } from "../../designs/api";
import { readNeeds } from "../../designs/editor";
import { browseLibrary, designList, workspaceHeader } from "../../designs/list";
import type { DesignQueue } from "../../designs/model";
import { handleOrderKey } from "../../designs/order";
import { designPage } from "../../designs/page";
import { DesignReads } from "../../designs/reads";
import { DesignSession } from "../../designs/session";
import { type Actions, button, notice } from "../../designs/view";
import { type ImportContext, LIBRARY, type ReturnPoint, restoreReturnFocus, signInHref } from "../../screen/navigation";
import { projectsIngress } from "../../screen/owner";
import "./my-designs.css";

class MyDesigns extends LitElement {
  static override properties = {
    point: { attribute: false },
    context: { attribute: false },
    runtime: { attribute: false },
  };

  declare point: ReturnPoint | undefined;
  declare context: ImportContext | undefined;
  declare runtime: BrowserRuntime | undefined;

  private readonly reads = new DesignReads(this);
  private readonly visit = new DesignSession(this.ownerDocument, {
    render: () => this.requestUpdate(),
    verify: () => this.verify(),
    signIn: () => this.signIn(),
  });
  private readonly actions: Actions = {
    id: (key) => this.visit.id(key),
    show: (screen, focus, verify) => {
      const queue = this.queue();
      if (!queue || this.visit.editor?.write.status === "saving") return;
      this.visit.show(screen, queue, focus);
      if (verify) this.verify();
    },
    save: (change, next, focus) => {
      const queue = this.queue();
      if (queue && this.activeRuntime) void this.visit.save(this.activeRuntime, queue, change, next, focus);
    },
    render: () => this.requestUpdate(),
    refresh: () => this.verify(),
  };
  private activeRuntime: BrowserRuntime | undefined;
  private identity: BrowserRuntime["session"] | undefined;
  private concealed = false;
  private verified = -1;
  private detailCheck = 0;
  private lastEditor: typeof this.visit.editor;
  private announcedScope: string | undefined;
  private restored: ReturnPoint | undefined;
  private readonly failedCovers = new Set<string>();
  private signInCheck = -1;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    const page = this.ownerDocument;
    this.concealed = page.hidden;
    page.addEventListener("visibilitychange", this.recheckVisibleVisit);
    page.defaultView?.addEventListener("focus", this.recheckVisibleVisit);
    page.defaultView?.addEventListener("popstate", this.onPop);
    page.defaultView?.addEventListener("pagehide", this.suspend);
    page.defaultView?.addEventListener("pageshow", this.onRestore);
  }

  override disconnectedCallback() {
    const page = this.ownerDocument;
    page.removeEventListener("visibilitychange", this.recheckVisibleVisit);
    page.defaultView?.removeEventListener("focus", this.recheckVisibleVisit);
    page.defaultView?.removeEventListener("popstate", this.onPop);
    page.defaultView?.removeEventListener("pagehide", this.suspend);
    page.defaultView?.removeEventListener("pageshow", this.onRestore);
    this.reset(false);
    super.disconnectedCallback();
  }

  private readonly suspend = () => {
    this.concealed = true;
    this.setAttribute("data-design-concealed", "");
    this.verify();
  };

  private readonly recheckVisibleVisit = () => {
    if (this.ownerDocument.hidden) return this.suspend();
    this.concealed = false;
    this.verify();
  };

  private readonly onRestore = (event: PageTransitionEvent) => {
    if (event.persisted) this.recheckVisibleVisit();
  };

  private readonly onPop = () => this.visit.pop(this.queue());

  private verify() {
    this.visit.check += 1;
    this.requestUpdate();
  }

  private queue() {
    const value = this.reads.queue.value;
    return !this.concealed &&
      this.verified === this.visit.check &&
      this.identity === this.activeRuntime?.session &&
      value?.status === "ready"
      ? value.data
      : undefined;
  }

  private reset(replacement: boolean) {
    this.visit.reset(replacement);
    this.verified = -1;
    this.signInCheck = -1;
    this.failedCovers.clear();
    if (replacement) this.restored = this.point;
  }

  private useRuntime() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (runtime !== this.activeRuntime || runtime.session !== this.identity) {
      this.reset(Boolean(this.identity));
      this.activeRuntime = runtime;
      this.identity = runtime.session;
    }
    return this.concealed ? undefined : runtime;
  }

  protected override willUpdate() {
    const runtime = this.useRuntime();
    const { visit, reads } = this;
    reads.bindQueue(runtime, visit.token, visit.check);
    if (runtime && reads.queue.value?.status === "ready" && this.verified !== visit.check) {
      this.verified = visit.check;
      visit.accept(reads.queue.value.data, this.point, this.context);
    }
    const queue = this.queue();
    const { editor } = visit;
    if (editor !== this.lastEditor) {
      this.lastEditor = editor;
      this.detailCheck += 1;
    }
    reads.bindDetails(
      runtime,
      `${visit.token}:${visit.check}:${this.detailCheck}`,
      editor && queue ? readNeeds(editor, queue) : {},
    );
  }

  private signIn() {
    if (this.signInCheck === this.visit.check || projectsIngress(this.ownerDocument)) return;
    this.signInCheck = this.visit.check;
    const href = signInHref(this.ownerDocument);
    if (href) this.ownerDocument.defaultView?.location.assign(href);
  }

  protected override updated() {
    if (!this.concealed) this.removeAttribute("data-design-concealed");
    const value = this.reads.queue.value;
    if (value?.status === "failed" && value.error instanceof DesignError && value.error.status === 401) this.signIn();
    const queue = this.queue();
    if (!queue) return;
    if (queue.scope !== this.announcedScope) {
      if (this.announcedScope !== undefined) this.restored = this.point;
      this.announcedScope = queue.scope;
      this.dispatchEvent(new CustomEvent("projects-scope", { detail: queue.scope, bubbles: true }));
    }
    this.visit.navigation?.restoreFocus(this, this.querySelector<HTMLElement>(".projects-my-designs-visit"));
    this.restoreRouteFocus(queue);
  }

  private restoreRouteFocus(queue: DesignQueue) {
    const point = this.point;
    if (!point || this.restored === point || !this.routeReady(queue, point)) return;
    this.restored = point;
    restoreReturnFocus(this, point);
  }

  private routeReady(queue: DesignQueue, point: ReturnPoint) {
    const screen = this.visit.editor?.screen;
    if (screen?.kind === "list") return this.listReady(queue, point);
    return (
      screen?.kind === "detail" &&
      point.trigger === `design:${screen.id}` &&
      this.reads.reference.value?.status === "ready"
    );
  }

  private listReady(queue: DesignQueue, point: ReturnPoint) {
    const status = this.reads.library.value?.status;
    return queue.items.length > 0 || point.trigger === LIBRARY || status === "ready" || status === "failed";
  }

  protected override render() {
    const queue = this.queue();
    const editor = this.visit.editor;
    if (this.concealed) return nothing;
    if (!queue || !editor) return this.feedback();
    const page = this.ownerDocument;
    const { actions, reads } = this;
    const view =
      editor.screen.kind === "list"
        ? designList({
            queue,
            actions,
            page,
            runtime: this.activeRuntime,
            library: reads.library.value,
            retry: () => reads.library.retry(),
            cover: {
              failed: this.failedCovers,
              onError: (source) => {
                this.failedCovers.add(source);
                this.requestUpdate();
              },
            },
          })
        : designPage({ queue, editor, actions, reads, page });
    return html`<div class="projects-my-designs-visit" tabindex="-1" @keydown=${(event: KeyboardEvent) => handleOrderKey(event, editor, queue, actions.render)}>${view}</div>`;
  }

  private feedback() {
    const value = this.reads.queue.value;
    if (value?.status === "failed")
      return html`${workspaceHeader()}<section class="projects-my-designs-panel">
      ${notice("Could not load My Designs.", "designs-read")}
      ${button("Refresh My Designs", this.actions.refresh)}${browseLibrary()}
    </section>`;
    if (value?.status === "signed-out")
      return html`${workspaceHeader()}<p role="status">Sign in to use My Designs.</p>`;
    if (value?.status === "not-installed")
      return html`${workspaceHeader()}<p role="status">Projects is not installed.</p>`;
    return html`${workspaceHeader()}<p role="status">Loading My Designs…</p>`;
  }
}

export { MyDesigns as element };
