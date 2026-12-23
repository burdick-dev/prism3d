import { type Resource, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { personalPrinter } from "../../fleet-data/fleet-printer";
import type { Printer, PrinterModel } from "../../fleet-data/printers";
import { type PrusaPrinter, prusaFleetResource } from "../../fleet-data/prusa-fleet";
import { modelsResource, printersOwner, printersResource } from "../../fleet-data/resources";
import { type EditorHost, LocalEditor } from "./local";
import { problem } from "./local-api";
import { AddLocalPrusa } from "./prusa/add-local";
import { PrusaEditor } from "./prusa/flow";
import { answer, banner, button, type Problem } from "./view";
import "./editor.css";

type Mode = "add" | "edit" | "link" | "prusa-return";
type Work =
  | { kind: "add" | "edit"; editor: LocalEditor }
  | { kind: "prusa"; editor: PrusaEditor }
  | { kind: "share"; editor: AddLocalPrusa };

let nextId = 0;
const sessionResource: Resource<Session> = {
  owner: { id: printersOwner.id },
  key: ["editor-session"],
  staleTime: Infinity,
  read: async ({ session }) => session,
};

class PrintersEditor extends LitElement {
  static override properties = {
    mode: {},
    printerId: { attribute: "printer-id" },
  };

  declare mode: Mode | undefined;
  declare printerId: Printer["id"] | undefined;

  private readonly models = new ResourceController<PrinterModel[]>(this);
  private readonly printers = new ResourceController<Printer[]>(this);
  private readonly personal = new ResourceController<PrusaPrinter[] | null>(this);
  private readonly admission = new ResourceController<Session>(this);
  private readonly uid = `printers-editor-${++nextId}`;
  private generation = 0;
  private session: Session | null | undefined;
  private work: Work | undefined;
  private focused: HTMLElement | undefined;
  private focusKey: string | undefined;
  private dialog: HTMLDialogElement | undefined;
  private closed = false;
  private consumedReturn = false;

  protected override createRenderRoot() {
    return this;
  }

  private get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  private get privateLink() {
    return this.mode === "link" && this.printerId?.startsWith("prusa:");
  }

  private get localRecord() {
    return this.mode === "edit" || (this.mode === "link" && !this.privateLink);
  }

  override disconnectedCallback() {
    if (this.dialog?.open) this.dialog.close();
    this.dialog = undefined;
    this.drop();
    this.session = undefined;
    this.admission.use(undefined, undefined);
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (!this.isConnected) return;
    const runtime = this.runtime;
    if (this.session === undefined) this.admission.use(runtime, sessionResource);
    if (!changed.has("mode") && !changed.has("printerId") && this.session === runtime.session) return;
    this.drop();
    this.closed = false;
    this.session = runtime.session;
    this.observe();
  }

  private observe() {
    const runtime = this.runtime;
    const mode = this.mode ?? "add";
    const admin = this.session?.access.role === "admin";
    const models = admin && (mode === "add" || mode === "edit" || this.privateLink);
    this.models.use(runtime, models ? modelsResource : undefined);
    this.printers.use(
      runtime,
      this.localRecord && this.printerId && (admin || mode === "link") ? printersResource : undefined,
    );
    this.personal.use(runtime, admin && this.privateLink ? prusaFleetResource : undefined);
  }

  private drop() {
    this.work?.editor.dispose();
    this.work = this.focused = undefined;
    this.generation += 1;
  }

  private host(): EditorHost {
    const generation = this.generation;
    return {
      runtime: this.runtime,
      document: this.ownerDocument,
      id: this.uid,
      update: () => {
        if (this.isConnected) this.requestUpdate();
      },
      close: (notice) => {
        if (generation === this.generation && this.isConnected) this.close(notice);
      },
    };
  }

  private close = (notice?: string) => {
    if (this.closed) return;
    this.closed = true;
    if (this.dialog?.open) this.dialog.close();
    this.drop();
    this.requestUpdate();
    this.dispatchEvent(
      new CustomEvent("printer-editor-close", {
        bubbles: true,
        composed: true,
        detail: notice ? { notice } : undefined,
      }),
    );
  };

  private openPrusa = () => {
    this.drop();
    this.work = { kind: "prusa", editor: new PrusaEditor(this.host(), false) };
    this.requestUpdate();
  };

  protected override updated() {
    if (!this.isConnected) return;
    const next = this.querySelector<HTMLDialogElement>("dialog.printers-editor-dialog") ?? undefined;
    if (next !== this.dialog && this.dialog?.open) this.dialog.close();
    this.dialog = next;
    if (next && !next.open) next.showModal();
    // When a Prusa review step appears it takes focus instead of the flow's persistent heading.
    const focus =
      this.querySelector<HTMLElement>(".printers-editor-step[data-pe-focus]") ??
      this.querySelector<HTMLElement>("[data-pe-focus]");
    const key = focus?.dataset["peFocus"];
    if (focus && (focus !== this.focused || key !== this.focusKey)) focus.focus();
    this.focused = focus ?? undefined;
    this.focusKey = key;
  }

  protected override render() {
    if (!this.isConnected || this.closed) return nothing;
    const { mode = "add", session } = this;
    if (!session) return this.status("signedOut", problem("signedOut").message);
    if (mode === "prusa-return") {
      if (this.work?.kind !== "prusa") {
        this.work = { kind: "prusa", editor: new PrusaEditor(this.host(), !this.consumedReturn) };
        this.consumedReturn = true;
      }
      return keyed(this.generation, this.work.editor.render());
    }
    if ((mode === "add" || mode === "edit" || this.privateLink) && session.access.role !== "admin")
      return this.status("admin_required", "You need workshop admin access to set up a local printer.");
    if (mode === "add") return this.renderAdd();
    if (this.privateLink) return this.renderPrivateLink();
    if (mode === "edit" || mode === "link") return this.renderLocalRecord(mode);
    return this.status("mode", "This printer editor mode is unavailable.");
  }

  private renderAdd() {
    this.work ??= { kind: "add", editor: new LocalEditor(this.host(), this.openPrusa) };
    if (this.work.kind === "prusa") return keyed(this.generation, this.work.editor.render());
    if (this.work.kind === "add") return keyed(this.generation, this.work.editor.render(this.models.value));
    return nothing;
  }

  private renderLocalRecord(mode: "edit" | "link") {
    const state = this.printers.value;
    const printer = answer(state)?.find(({ id }) => id === this.printerId);
    if (!printer || (mode === "link" && printer.model.protocol !== "prusalink")) {
      if (this.work) this.drop();
      return this.missing(Boolean(this.printerId), state, () => this.printers.retry());
    }
    if (mode === "edit") {
      if (this.work?.kind !== "edit")
        this.work = { kind: "edit", editor: new LocalEditor(this.host(), this.openPrusa, printer) };
      return keyed(
        this.generation,
        html`
        ${state?.status === "failed" ? banner({ code: "stale", message: "The printer list could not be refreshed." }) : nothing}
        ${this.work.editor.render(this.models.value, printer)}`,
      );
    }
    if (this.work?.kind !== "prusa")
      this.work = { kind: "prusa", editor: new PrusaEditor(this.host(), false, printer) };
    return keyed(this.generation, this.work.editor.render());
  }

  private renderPrivateLink() {
    const state = this.personal.value;
    // A private binding is usable only while the server still advertises it with the same revision.
    const printer =
      state?.status === "ready"
        ? state.data?.find((item) => item.can_add_local && personalPrinter(item, null).id === this.printerId)
        : undefined;
    if (!printer) {
      if (this.work) this.drop();
      return this.missing(true, state, () => this.personal.retry());
    }
    if (this.work?.kind !== "share") this.work = { kind: "share", editor: new AddLocalPrusa(this.host(), printer) };
    return keyed(this.generation, this.work.editor.render(this.models.value));
  }

  private missing(present: boolean, state: { status: string } | undefined, retry: () => void) {
    if (present && (!state || state.status === "loading"))
      return html`<p class="printers-editor-hint" role="status">Loading printer…</p>`;
    if (state?.status === "failed") return this.status("printer_list", "The printer list could not be read.", retry);
    if (state?.status === "not-installed") return this.status("not_installed", "Printers is not installed.");
    return this.status("not_found", "That printer is no longer available.");
  }

  private status(code: Problem["code"], message: string, retry?: () => void) {
    return html`${banner({ code, message })}<div class="printers-editor-actions">${button("Cancel", () => this.close())}
      ${retry ? button("Retry", retry) : nothing}</div>`;
  }
}

export { PrintersEditor as element };
