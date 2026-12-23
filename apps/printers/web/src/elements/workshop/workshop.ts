import { runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import { cache } from "lit/directives/cache.js";
import { publication } from "../../fleet-data/publication";
import "./workshop.css";

type Editor = { mode: "add" | "prusa-return" } | { mode: "edit" | "link"; id: string };

/** Route layout. The fleet and editor place their own data and controls. */
class PrintersWorkshop extends LitElement {
  static override properties = { prusaReturn: { attribute: "prusa-return", type: Boolean } };
  declare prusaReturn: boolean;
  private editor: Editor | undefined;

  constructor() {
    super();
    this.prusaReturn = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  private open = (event: CustomEvent<Editor>) => {
    this.editor = event.detail;
    this.requestUpdate();
  };

  private close = (event: CustomEvent<{ notice?: string } | undefined>) => {
    this.prusaReturn = false;
    this.editor = undefined;
    this.requestUpdate();
    void this.updateComplete.then(() => {
      const fleet = this.querySelector("printers-fleet");
      fleet?.dispatchEvent(new CustomEvent("printers-fleet-return", { detail: event.detail }));
    });
  };

  protected override render() {
    const access = runtimeFor(this.ownerDocument).session?.access;
    const returning = this.prusaReturn && access && access.role !== "guest";
    const editor = this.editor ?? (returning ? { mode: "prusa-return" as const } : undefined);
    return html`<div class="printers-workshop-view" @printer-editor-open=${this.open} @printer-editor-close=${this.close}>
      ${cache(editor ? this.editorView(editor) : html`${publication(this, "printers-fleet")}`)}
    </div>`;
  }

  private editorView(editor: Editor) {
    return publication(this, "printers-editor", {
      attributes: { mode: editor.mode, "printer-id": "id" in editor ? editor.id : undefined },
    });
  }
}

export { PrintersWorkshop as element };
