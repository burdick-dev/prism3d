import { type ReadValue, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { type CalibrationAnswer, calibrationFor, failure, forbidden, signedOut } from "./data";
import type { Command, PrinterId } from "./model";
import { References } from "./references";
import { PlateSession, problem } from "./session";
import "./feedback.css";
import "./plate-check.css";
import "./photo.css";

let sequence = 0;
const apiDirectory = "/api/printers/";

class PrintersPlateCheck extends LitElement {
  static override properties = { printerId: { attribute: "printer-id" } };
  declare printerId: PrinterId | null;

  private readonly uid = `printers-plate-check-${++sequence}`;
  private readonly read = new ResourceController<CalibrationAnswer>(this);
  private readonly references = new References(this, this.uid);
  private boundId: PrinterId | null = null;
  private access: Session | null = null;
  private visit: PlateSession | undefined;
  private retrying: { readonly previous: ReadValue<CalibrationAnswer> | undefined } | undefined;
  private authReported = false;

  constructor() {
    super();
    this.printerId = null;
    this.addController(this.references);
  }

  protected override createRenderRoot() {
    return this;
  }

  private get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  private get ingressPath() {
    const base = this.runtime.apiBase("printers");
    return base?.endsWith(apiDirectory) ? base.slice(0, -apiDirectory.length) : "";
  }

  override disconnectedCallback() {
    this.reset();
    this.boundId = null;
    this.read.use(undefined, undefined);
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    const access = this.runtime.session;
    if (this.printerId !== this.boundId) {
      this.reset();
      this.boundId = this.printerId;
      this.read.use(this.runtime, this.boundId ? calibrationFor(this.boundId) : undefined);
    }
    if (access !== this.access) {
      this.reset();
      this.access = access;
    }
    this.updateVisit();
  }

  private updateVisit() {
    const current = this.read.value;
    if (this.retrying && this.retrying.previous !== current) this.retrying = undefined;
    if (this.retrying || !this.boundId || this.access?.access.role !== "admin") return;
    const answer = current?.status === "ready" ? current.data : undefined;
    if (answer) {
      this.visit ??= new PlateSession(answer.data, this.boundId, this.references, this.uid, () => this.requestUpdate());
      this.visit.sync(answer.data);
    } else if (current?.status === "failed") {
      this.references.close();
      if (failure(current.error).blocksEdits) this.dropVisit();
    }
  }

  protected override updated() {
    const current = this.read.value;
    const expired =
      this.visit?.problem?.code === "signed_out" ||
      (current?.status === "failed" && failure(current.error).code === "signed_out");
    if (!expired || this.authReported || this.ingressPath) return;
    const location = this.ownerDocument.defaultView?.location;
    if (!location) return;
    this.authReported = true;
    location.assign(`/login?next=${encodeURIComponent(location.pathname + location.search)}`);
  }

  private dropVisit() {
    this.visit?.dispose();
    this.visit = undefined;
  }

  private reset() {
    this.dropVisit();
    this.retrying = undefined;
    this.authReported = false;
  }

  private readonly reload = () => {
    this.dropVisit();
    this.retrying = { previous: this.read.value };
    this.read.retry();
    this.requestUpdate();
  };

  private submit(visit: PlateSession, command: Command) {
    if (this.read.value?.status !== "ready") return;
    const id = this.printerId;
    const runtime = this.runtime;
    const access = runtime.session;
    void visit.submit(
      runtime,
      command,
      () => this.isConnected && this.printerId === id && runtime.session === access && this.visit === visit,
    );
  }

  private body() {
    if (!this.printerId) return problem({ code: "not_found", message: "Printer not found." });
    if (!this.runtime.apiBase("printers"))
      return problem({ code: "not_installed", message: "Printers is not installed." });
    if (!this.access) return problem(signedOut);
    if (this.access.access.role !== "admin") return problem(forbidden);
    const current = this.read.value;
    if (this.retrying || !current || current.status === "loading") {
      return html`<p class="printers-plate-check-copy" role="status" data-action="loading">Loading plate check…</p>`;
    }
    if (current.status === "failed") return this.readProblem(current);
    const visit = this.visit;
    if (!visit) return nothing;
    const error = visit.problem;
    if (error?.blocksEdits) return problem(error, this.reload);
    return visit.render((command) => this.submit(visit, command));
  }

  private readProblem(current: Extract<ReadValue<CalibrationAnswer>, { status: "failed" }>) {
    const error = failure(current.error);
    if (!error.blocksEdits && current.data && this.visit) {
      return html`${problem({ ...error, message: `${error.message} The displayed calibration may be out of date.` }, this.reload)}
        <div .inert=${true}>${this.visit.render(() => {})}</div>`;
    }
    return problem(error, this.reload);
  }

  protected override render() {
    const current = this.read.value;
    const name =
      this.access?.access.role === "admin" &&
      (current?.status === "ready" || (current?.status === "failed" && !failure(current.error).blocksEdits))
        ? current.data?.data.name
        : undefined;
    return html`<div class="printers-plate-check-page">
      <header class="printers-plate-check-header">
        <p class="printers-plate-check-breadcrumb">
          <a class="printers-plate-check-back" href=${`${this.ingressPath}/`} aria-label="Back to Printers">Printers</a>${name ? `   /   ${name}   /   Camera` : nothing}
        </p>
        <div class="printers-plate-check-title">
          <h1 class="printers-plate-check-page-title">Plate check</h1>
          <span class="printers-plate-check-advisory-badge">Advisory only</span>
        </div>
        <p class="printers-plate-check-copy">Compare a fresh view with an empty plate. Always inspect the printer in person before starting.</p>
      </header>
      ${this.body()}
    </div>`;
  }
}

export { PrintersPlateCheck as element };
