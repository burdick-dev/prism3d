import type { BrowserRuntime, Session } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing, type ReactiveController } from "lit";
import { alert, status } from "./controls";
import type { PolicyEditor } from "./editor";
import type { StorageLocation } from "./scope";

export type { StorageLocation } from "./scope";

const loadPolicyEditor = () => import("./editor");

let nextPanel = 0;
type Module =
  | { readonly status: "closed" | "loading" | "failed" }
  | { readonly status: "loaded"; readonly editor: PolicyEditor };

export class RevisionPolicies implements ReactiveController {
  private readonly id = `projects-revisions-${++nextPanel}`;
  private open = false;
  private module: Module = { status: "closed" };
  private runtime: BrowserRuntime | undefined;
  private identity: { readonly runtime: BrowserRuntime; readonly session: Session | null } | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly loadEditor: typeof loadPolicyEditor = loadPolicyEditor,
  ) {
    host.addController(this);
  }

  use(runtime: BrowserRuntime | undefined) {
    this.runtime = runtime;
    if (runtime && (runtime !== this.identity?.runtime || runtime.session !== this.identity?.session)) {
      this.identity = { runtime, session: runtime.session };
      this.close();
    }
    this.bind();
  }

  hostDisconnected() {
    this.close();
  }

  private close() {
    this.open = false;
    if (this.module.status === "loaded") this.module.editor.reset();
    this.bind();
  }

  private bind() {
    const runtime = this.runtime;
    const role = runtime?.session?.access.role;
    const allowed = role === "admin" || role === "member";
    if (this.module.status === "loaded") this.module.editor.use(this.open && allowed ? runtime : undefined);
  }

  private toggle = () => {
    if (this.open) this.close();
    else {
      this.open = true;
      this.bind();
      if (this.module.status === "closed") void this.load();
    }
    this.host.requestUpdate();
  };

  private async load() {
    this.module = { status: "loading" };
    try {
      const { PolicyEditor } = await this.loadEditor();
      this.module = { status: "loaded", editor: new PolicyEditor(this.host, this.id) };
      this.bind();
    } catch {
      this.module = { status: "failed" };
    }
    this.host.requestUpdate();
  }

  render(locations: readonly StorageLocation[] | undefined) {
    if (locations === undefined) return status("loading_scopes", "Loading policy scopes…");
    return html`
      <div>
        <button class="projects-settings-revision-button projects-settings-revision-secondary" type="button" aria-expanded=${this.open}
          aria-controls=${this.id} @click=${this.toggle}>Revision policies</button>
        <div id=${this.id}>${this.open ? this.renderEditor(locations) : nothing}</div>
      </div>
    `;
  }

  private renderEditor(locations: readonly StorageLocation[]) {
    if (this.module.status === "loaded") return this.module.editor.render(locations);
    if (this.module.status === "failed") {
      return alert("editor_unavailable", "Could not open revision policies. Reload the page to try again.");
    }
    return status("loading", "Loading revision policies…");
  }
}
