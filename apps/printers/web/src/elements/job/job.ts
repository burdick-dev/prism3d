import { type BrowserRuntime, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { createRef, ref } from "lit/directives/ref.js";
import { clearPlate } from "../../fleet-data/commands";
import type { Printer } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { notices } from "../../fleet-data/requests";
import { type JobDisplay, projectJob } from "./job-display";
import { jobHeadline, jobLines, preparationAdvisory, progressBar, stateLine } from "./job-view";
import { PlateImage } from "./plate-image";
import { PreparationMotion } from "./preparation-motion";
import { RecoveryController } from "./recovery-controller";
import { jobFault, type Selection } from "./recovery-view";
import "./job.css";

type Clearing = { state: "ready" } | { state: "clearing" } | { state: "refused"; notice: string };
let nextWarning = 0;

class PrintersJob extends LitElement {
  static override properties = {
    printer: { attribute: false },
    link: { attribute: false },
    printTotal: { attribute: "print-total" },
    canOperate: { type: Boolean, attribute: "can-operate" },
  };

  declare printer: Printer | undefined;
  declare link: PrusaLink | undefined;
  declare printTotal: string | undefined;
  declare canOperate: boolean | undefined;

  private display: JobDisplay | null = null;
  private projected = "";
  private session: Session | null = null;
  private dirty = true;
  private readonly plateImage = new PlateImage();
  private readonly recovery = new RecoveryController(this, () => this.refresh());
  private readonly confirmation = {
    warningId: `printers-job-recovery-warning-${++nextWarning}`,
    legend: createRef<HTMLLegendElement>(),
  };
  private selection: Selection | null = null;
  private focusLegend = false;
  private focusAfterUpdate: HTMLButtonElement | null = null;
  private clearing: Clearing = { state: "ready" };
  private clearTarget = "";
  private readonly preparationMotion = new PreparationMotion();

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.refresh();
  }

  override disconnectedCallback() {
    this.plateImage.disconnect();
    super.disconnectedCallback();
    this.clearing = { state: "ready" };
    this.selection = null;
    this.focusLegend = false;
    this.focusAfterUpdate = null;
  }

  private get source() {
    return this.link?.local ?? this.printer;
  }

  private project(printer: Printer, session: Session | null) {
    return projectJob(
      printer,
      this.link,
      this.printTotal,
      Boolean(session && this.canOperate),
      session?.access.role === "admin",
    );
  }

  protected override shouldUpdate() {
    const printer = this.source;
    const session = printer ? runtimeFor(this.ownerDocument).session : null;
    const display = printer ? this.project(printer, session) : null;
    // Rebuilt snapshots can carry new fans, temperatures, cameras or spool metadata
    // without changing any rendered job value or action target.
    const projected = JSON.stringify(display);
    const changed = this.dirty || projected !== this.projected || session !== this.session;
    this.display = display;
    this.projected = projected;
    this.dirty = false;
    return changed;
  }

  protected override willUpdate() {
    const runtime = this.source ? runtimeFor(this.ownerDocument) : undefined;
    const session = runtime?.session ?? null;
    const target = JSON.stringify(this.display?.clear ?? null);
    if (session !== this.session || target !== this.clearTarget) this.clearing = { state: "ready" };
    this.clearTarget = target;
    if (session !== this.session) this.selection = null;
    this.session = session;
    this.recovery.use(runtime, this.display?.recovery ?? null);
    const { view, unread } = this.recovery;
    const selected = this.selection;
    if (
      selected &&
      (view.state !== "offered" ||
        unread ||
        view.offer !== selected.offer ||
        view.code !== this.display?.recovery?.code ||
        !view.actions.includes(selected.action))
    ) {
      this.selection = null;
    }
  }

  protected override updated() {
    this.dirty = false;
    if (this.focusLegend) this.confirmation.legend.value?.focus();
    this.focusLegend = false;
    this.focusAfterUpdate?.focus();
    this.focusAfterUpdate = null;
  }

  protected override render() {
    const display = this.display;
    if (!display) return nothing;
    const { state, printTotal, headline, advisory, fault, announcement, recovery, clear } = display;
    return html`
      ${preparationAdvisory(advisory)}
      <section class="printers-job-block" aria-label="Job" data-state=${state}>
        ${stateLine(display)}
        ${jobHeadline(headline)}
        ${this.renderJobLines(display)}
        ${printTotal ? html`<p class="printers-job-detail">${printTotal}</p>` : nothing}
        ${this.renderBar(display)}
        ${jobFault(fault, announcement, recovery?.code, this.recovery, this.selection, this.confirmation, this.recoveryEvents)}
        ${clear ? this.renderClear() : nothing}
      </section>
    `;
  }

  private renderJobLines(display: JobDisplay) {
    const lines = jobLines(display);
    const { plate, name } = display;
    if (!plate || !name) return lines;
    const base = runtimeFor(this.ownerDocument).apiBase("printers");
    if (!base) return lines;
    const src = `${base}${encodeURIComponent(plate.id)}/plate-image?image=${encodeURIComponent(plate.image)}`;
    return html`<div class="printers-job-with-image">
      ${this.plateImage.render(src, name)}
      <div class="printers-job-image-details">${lines}</div>
    </div>`;
  }

  private renderBar({ preparing, progress }: JobDisplay) {
    if (preparing) {
      return html`<div class="printers-job-bar" role="progressbar" aria-label="Preparing">
        <span ${ref(this.preparationMotion.bind)} class="printers-job-segment printers-job-moving"></span>
      </div>`;
    }
    return progress === null ? nothing : progressBar(progress);
  }

  private renderClear() {
    const busy = this.clearing.state === "clearing";
    return html`<div class="printers-job-clear">
      <p class="printers-job-clear-label">Clear the plate before the next print</p>
      <button class="printers-job-button" type="button" ?disabled=${busy} aria-busy=${busy} @click=${this.clearPlate}>Plate cleared</button>
      ${this.clearing.state === "refused" ? html`<p class="printers-job-clear-error" role="alert">${this.clearing.notice}</p>` : nothing}
    </div>`;
  }

  private async clearPlate() {
    const printer = this.source;
    if (!printer || this.clearing.state === "clearing") return;
    const runtime = runtimeFor(this.ownerDocument);
    const target = this.project(printer, runtime.session).clear;
    if (!target || JSON.stringify(target) !== this.clearTarget) return;
    const pending = { state: "clearing" } as const;
    this.clearing = pending;
    this.refresh();
    const notice = await this.clearNotice(runtime, printer);
    if (this.clearing !== pending) return;
    this.clearing = notice === null ? { state: "ready" } : { state: "refused", notice };
    this.refresh();
  }

  private async clearNotice(runtime: BrowserRuntime, printer: Printer) {
    try {
      const result = await clearPlate(runtime, printer);
      return result.ok ? null : result.notice;
    } catch {
      return notices.lost;
    }
  }

  private readonly recoveryEvents = {
    choose: (selection: Selection) => {
      this.selection = selection;
      this.focusLegend = true;
      this.refresh();
    },
    cancel: () => {
      this.focusAfterUpdate = this.selection?.opener ?? null;
      this.selection = null;
      this.refresh();
    },
    confirm: (offer: Selection["offer"], action: Selection["action"]) => {
      void this.recovery.submit(offer, action);
    },
    check: () => {
      void this.recovery.check();
    },
  };

  private refresh() {
    this.dirty = true;
    this.requestUpdate();
  }
}

export { PrintersJob as element };
