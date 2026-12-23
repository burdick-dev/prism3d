import { type BrowserRuntime, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import { getFilament } from "../../data/catalog";
import { type FileKind, MAX_INVOICE_BYTES, readInvoice } from "../../data/invoice";
import { focusArrival } from "../../data/location";
import { getPlaces, type Places } from "../../data/places";
import { keys, readValue, resource } from "../../data/query";
import { SignedOut } from "../../data/request";
import { capabilities } from "../../host";
import { noProviders } from "../../invoice/providers";
import { type IntakeStep, oversized, type Review, readWithModels, unsent } from "../../invoice/reading";
import { type Choices, choices } from "../../settings/invoice";
import { NarrowViewport, uniqueId } from "../../ui";
import { aiFailed, aiReading, intakeTitle } from "./ai-views";
import { choose, fileProblem, type Picker, reading } from "./intake";
import { ReviewFlow } from "./review-flow";
import "./invoice.css";
import "./controls.css";

const placesResource = resource(keys.places, (context) => getPlaces(context));
type CatalogPage = Awaited<ReturnType<typeof getFilament>>;
type Screen = Exclude<IntakeStep, Review> | { kind: "review"; flow: ReviewFlow };

class FilamentInvoice extends LitElement {
  static override properties = { search: { type: String } };
  declare search: string;

  private readonly idBase = uniqueId("filament-invoice");
  private readonly narrow = new NarrowViewport(this);
  private readonly models = new ResourceController<Choices>(this);
  private readonly catalog = new ResourceController<CatalogPage>(this);
  private readonly places = new ResourceController<Places>(this);
  private runtime: BrowserRuntime | undefined;
  private session: Session | null = null;
  private modelsNeeded = false;
  private placesNeeded = false;
  private catalogId: string | undefined;
  private shownTitle: string | undefined;
  private step: Screen = { kind: "choose" };
  private pending: AbortController | null = null;
  private retryFile: { blob: File; file: FileKind } | null = null;
  private over = false;
  private rejection: Parameters<Picker["onReject"]>[0] | null = null;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener("pagehide", this.again);
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener("pagehide", this.again);
    this.reset();
    this.shownTitle = undefined;
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    const runtime = runtimeFor(this.ownerDocument);
    const replaced = this.runtime !== runtime || this.session !== runtime.session;
    if (replaced) {
      this.reset();
      this.runtime = runtime;
      this.session = runtime.session;
    }
    this.bindReads(runtime, replaced);
  }

  private bindReads(runtime: BrowserRuntime, replaced: boolean) {
    const models = capabilities().invoiceAi;
    if (replaced || this.modelsNeeded !== models) {
      this.modelsNeeded = models;
      this.models.use(runtime, models ? choices : undefined);
    }
    const flow = this.step.kind === "review" ? this.step.flow : undefined;
    const places = flow?.needsPlaces ?? false;
    if (replaced || this.placesNeeded !== places) {
      this.placesNeeded = places;
      this.places.use(runtime, places ? placesResource : undefined);
    }
    const id = flow?.filamentId;
    if (replaced || this.catalogId !== id) {
      this.catalogId = id;
      this.catalog.use(
        runtime,
        id ? resource(["catalog", "filament", id], (context) => getFilament(id, context)) : undefined,
      );
    }
  }

  protected override updated() {
    const heading = this.querySelector<HTMLHeadingElement>(".filament-invoice-heading");
    if (!heading) return;
    const title = heading.textContent;
    if (this.shownTitle === undefined) focusArrival(heading);
    else if (this.shownTitle !== title) heading.focus();
    this.shownTitle = title ?? undefined;
  }

  protected override render() {
    const data = this.reviewData();
    const title = this.step.kind === "review" ? this.step.flow.title(data) : intakeTitle(this.step);
    return html`<header class="filament-invoice-header"><h1 class="filament-invoice-heading" tabindex="-1">${title}</h1></header>
      ${this.step.kind === "review" ? this.step.flow.view(data, this.again) : this.intake(this.step)}`;
  }

  private reviewData() {
    const catalog = readValue(this.catalog.value);
    const places = readValue(this.places.value);
    return {
      filament: catalog.value?.filament ?? null,
      catalogReady: this.catalog.value?.status === "ready",
      catalogFailed: catalog.error !== null,
      retryCatalog: () => this.catalog.retry(),
      places: { places: places.value?.places ?? [], unread: places.error !== null },
    };
  }

  private intake(step: Exclude<Screen, { kind: "review" }>) {
    const allowAi = capabilities().invoiceAi;
    switch (step.kind) {
      case "choose": {
        const { value } = readValue(this.models.value);
        return choose({
          id: `${this.idBase}-file`,
          allowAi,
          chosen: value ? value.preferred !== null : null,
          narrow: this.narrow.value,
          picker: {
            over: this.over,
            rejection: this.rejection,
            onOver: (over) => {
              this.over = over;
              this.requestUpdate();
            },
            onReject: (rejection) => {
              this.rejection = rejection;
              this.requestUpdate();
            },
            onFile: (file) => void this.read(file),
          },
        });
      }
      case "reading":
        return reading(step.name, this.again);
      case "problem":
        return fileProblem(step.problem, allowAi, this.again);
      case "ai-reading":
        return aiReading(step, this.again);
      case "ai-failed":
        return aiFailed(step.file, step.outcome, { onAgain: this.again, onRetry: () => void this.retry() });
      default: {
        const unreachable: never = step;
        throw new Error(`Unexpected invoice step: ${unreachable}`);
      }
    }
  }

  private again = () => {
    this.reset();
    this.requestUpdate();
  };

  private reset() {
    this.pending?.abort();
    this.pending = null;
    this.retryFile = null;
    if (this.step.kind === "review") this.step.flow.dispose();
    this.over = false;
    this.rejection = null;
    this.step = { kind: "choose" };
  }

  private show(step: IntakeStep) {
    this.step = step.kind === "review" ? { kind: "review", flow: this.openReview(step) } : step;
    this.requestUpdate();
  }

  private openReview(step: Review) {
    this.retryFile = null;
    const session = this.session;
    const flow: ReviewFlow = new ReviewFlow(
      step,
      this.idBase,
      () => this.requestUpdate(),
      () =>
        this.isConnected && this.runtime?.session === session && this.step.kind === "review" && this.step.flow === flow,
    );
    return flow;
  }

  private async read(blob: File) {
    this.reset();
    if (blob.size > MAX_INVOICE_BYTES) return this.show(oversized);
    this.show({ kind: "reading", name: blob.name });
    await this.run(async (signal) => {
      const result = await readInvoice(blob, signal);
      signal.throwIfAborted();
      if (result.ok) return { kind: "review", name: blob.name, review: result.review, note: null };
      if (!capabilities().invoiceAi || result.problem.code !== "no_parser")
        return { kind: "problem", problem: result.problem };
      return this.askModels(blob, result.problem.kind, signal);
    });
  }

  private async retry() {
    const retryFile = this.retryFile;
    if (retryFile) await this.run((signal) => this.askModels(retryFile.blob, retryFile.file, signal));
  }

  private askModels(blob: File, file: FileKind, signal: AbortSignal) {
    this.retryFile = { blob, file };
    const name = blob.name;
    this.show({ kind: "ai-reading", name, file, backup: null });
    const runtime = runtimeFor(this.ownerDocument);
    return readWithModels({
      blob,
      file,
      signal,
      onBackup: (backup) => this.show({ kind: "ai-reading", name, file, backup }),
      noProviders: () => noProviders(runtime, signal, uniqueId("invoice-provider-check")),
    });
  }

  private async run(read: (signal: AbortSignal) => Promise<IntakeStep>) {
    this.pending?.abort();
    const pending = new AbortController();
    this.pending = pending;
    const isCurrent = () =>
      this.pending === pending && !pending.signal.aborted && this.runtime?.session === this.session;
    try {
      const result = await read(pending.signal);
      if (isCurrent()) this.show(result);
    } catch (error) {
      if (isCurrent() && !(error instanceof SignedOut)) this.show({ kind: "problem", problem: unsent });
    } finally {
      if (this.pending === pending) this.pending = null;
    }
  }
}

export { FilamentInvoice as element };
