import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { LitElement, nothing } from "lit";
import { createRef } from "lit/directives/ref.js";
import { type PersonalPrinter, personalPrinter } from "../../fleet-data/fleet-printer";
import type { PrusaEdit, PrusaPrinter } from "../../fleet-data/prusa-fleet";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { BorrowedBinding, type Mode, targetOf } from "./binding";
import { type Draft, draftFor, editChanges } from "./edit";
import { privateAction } from "./private-action";
import { PrivateSnapshot } from "./snapshot";
import { detailsView, editDialog, type Feedback, type PrivateAction, removeDialog, snapshotView } from "./views";
import "./prusa.css";

let instances = 0;

class PrintersPrusa extends LitElement {
  static override properties = {
    snapshot: { attribute: false },
    printer: { attribute: false },
    link: { attribute: false },
    mode: { attribute: false },
    detailsVisible: { attribute: false },
  };

  declare snapshot: PrusaPrinter | undefined;
  declare printer: PersonalPrinter | undefined;
  declare link: PrusaLink | undefined;
  declare mode: Mode | undefined;
  declare detailsVisible: boolean | undefined;

  private readonly uid = `printers-prusa-${++instances}`;
  private readonly photo = new PrivateSnapshot(() => this.requestUpdate());
  private readonly binding = new BorrowedBinding(
    this,
    () => this.borrowed,
    () => this.viewMode,
    () => this.reset(),
  );
  private readonly photoTrigger = createRef<HTMLButtonElement>();
  private readonly dialog = createRef<HTMLDialogElement>();
  private readonly modalFocus = createRef<HTMLElement>();
  private runtime: BrowserRuntime | undefined;
  private source: PrusaPrinter | undefined;
  private opener: HTMLElement | undefined;
  private draft: Draft | undefined;
  private feedback: Feedback = { state: "idle" };
  private confirmUnlink = false;
  private dismissed = false;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.runtime = this.binding.connect();
    this.requestUpdate();
  }

  override disconnectedCallback() {
    this.binding.disconnect();
    this.runtime = undefined;
    this.closeModal();
    super.disconnectedCallback();
  }

  private get borrowed() {
    return this.snapshot ?? this.printer?.snapshot;
  }

  private get viewMode(): Mode {
    return this.mode ?? "details";
  }

  private reset() {
    this.photo.close();
    this.source = undefined;
    this.draft = undefined;
    this.feedback = { state: "idle" };
    this.confirmUnlink = false;
    this.dismissed = false;
    this.closeModal();
  }

  protected override willUpdate() {
    if (!this.runtime) return;
    this.source = this.binding.sync(this.runtime);
    if (this.source && this.viewMode === "edit") this.draft ??= draftFor(this.source);
  }

  protected override updated() {
    const dialog = this.dialog.value;
    if (!dialog || dialog.open || !dialog.isConnected) return;
    const active = this.ownerDocument.activeElement;
    if (!this.opener && active instanceof HTMLElement) this.opener = active;
    dialog.showModal();
    this.modalFocus.value?.focus();
  }

  private closeModal() {
    if (this.dialog.value?.open) this.dialog.value.close();
    if (this.opener?.isConnected) this.opener.focus();
    this.opener = undefined;
  }

  private close = () => {
    this.dismissed = true;
    this.closeModal();
    this.requestUpdate();
    this.emit("printers-prusa-close");
  };

  private cancel = (event?: Event) => {
    event?.preventDefault();
    if (this.feedback.state !== "busy") this.close();
  };

  private emit(name: string, detail?: object) {
    this.dispatchEvent(new CustomEvent(name, { detail, bubbles: true, composed: true }));
  }

  private recheck = () => this.emit("printers-prusa-recheck");

  private requestPhoto = () => {
    const { runtime, source } = this;
    if (!runtime || !source) return;
    const signal = this.binding.signal(runtime);
    if (!signal) return;
    void this.photo.request(
      runtime,
      targetOf(source),
      signal,
      () => this.binding.signal(runtime) === signal,
      this.recheck,
    );
  };

  private closePhoto = () => {
    const runtime = this.runtime;
    const signal = runtime && this.binding.signal(runtime);
    this.photo.close();
    // The trigger was disabled during a pending photo. Wait for the same button to be enabled again.
    void this.updateComplete.then(
      () => {
        if (signal && !signal.aborted) this.photoTrigger.value?.focus();
      },
      () => {},
    );
  };

  private save = () => {
    if (!this.source || !this.draft) return;
    const changes = editChanges(this.source, this.draft);
    if (changes) void this.run(changes);
  };

  private unlink = () => {
    if (this.feedback.state === "busy" || !this.source?.local_id) return;
    // Use a separate accessible confirmation and focus its Cancel button.
    if (this.dialog.value?.open) this.dialog.value.close();
    this.confirmUnlink = true;
    this.requestUpdate();
  };

  private addLocal = () => {
    const source = this.source;
    if (this.feedback.state === "busy" || source?.can_add_local !== true || source.local_id) return;
    const { id } = personalPrinter(source, null);
    this.close();
    this.emit("printer-editor-open", { mode: "link", id });
  };

  private async run(intent: PrusaEdit | "refresh" | "remove") {
    const { runtime, source } = this;
    if (!runtime || !source || this.feedback.state === "busy") return;
    const lease = this.binding.signal(runtime);
    if (!lease) return;
    const action: PrivateAction = typeof intent === "string" ? intent : "edit";
    this.feedback = { state: "busy" };
    this.requestUpdate();
    const target = targetOf(source);
    let status: number;
    try {
      status = await runtime.mutate(privateAction, { target, action: intent, lease });
    } catch {
      status = 0;
    }
    if (this.binding.signal(runtime) !== lease) return;
    this.feedback = status === 204 ? { state: "idle" } : { state: "failed", action };
    this.requestUpdate();
    if (status === 204 && (intent === "remove" || (typeof intent !== "string" && intent.cloud_snapshots === false))) {
      this.binding.revokePhotos(target);
    }
    if (status === 204 && action !== "refresh") this.close();
    if ([401, 403, 404, 409, 412].includes(status)) this.recheck();
  }

  private dialogView(printer: PrusaPrinter) {
    const view = {
      id: this.uid,
      printer,
      dialog: this.dialog,
      focus: this.modalFocus,
      feedback: this.feedback,
      cancel: this.cancel,
    };
    if (this.viewMode === "remove" || this.confirmUnlink) return removeDialog(view, () => void this.run("remove"));
    if (!this.draft) return nothing;
    return editDialog({
      ...view,
      draft: this.draft,
      patch: (change) => {
        if (!this.draft || this.feedback.state === "busy") return;
        this.draft = { ...this.draft, ...change };
        this.requestUpdate();
      },
      save: this.save,
      unlink: this.unlink,
      addLocal: this.addLocal,
    });
  }

  protected override render() {
    const source = this.source;
    if (!source || this.dismissed) return nothing;
    if (this.viewMode === "snapshot") {
      return snapshotView(this.photo.view, this.photoTrigger, this.requestPhoto, this.closePhoto, (url) =>
        this.photo.imageFailed(url),
      );
    }
    if (this.viewMode !== "details") return this.dialogView(source);
    return detailsView({
      source,
      printer: this.printer,
      link: this.link,
      visible: this.detailsVisible !== false,
      admin: this.runtime?.session?.access.role === "admin",
      feedback: this.feedback,
      refresh: () => void this.run("refresh"),
    });
  }
}

export { PrintersPrusa as element };
