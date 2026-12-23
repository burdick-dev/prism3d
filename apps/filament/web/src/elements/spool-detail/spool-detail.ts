import { type BrowserRuntime, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { appHref } from "../../app-path";
import { SignedOut } from "../../data/errors";
import { getSuggestion, type Suggestion } from "../../data/linking";
import { focusArrival } from "../../data/location";
import { keys, readValue, resource } from "../../data/query";
import { mySpoolsAddress } from "../../data/remembered-search";
import type { Spool } from "../../data/spools";
import { capabilities } from "../../host";
import { link } from "../../link";
import { SpoolContent } from "../../spool-page/content";
import { problem } from "../../spool-page/markup";
import { SpoolReadError, spoolResource } from "../../spool-resource";
import "./spool-detail.css";

class FilamentSpoolDetail extends LitElement {
  static override properties = {
    recordId: { attribute: "record-id" },
    search: { attribute: "search" },
  };
  declare recordId: string | undefined;
  declare search: string | undefined;
  private readonly record = new ResourceController<Spool | null>(this);
  private readonly suggestion = new ResourceController<Suggestion | null>(this);
  private readonly content = new SpoolContent(this);
  private session: Session | null = null;
  private code = "";
  private suggestedCode: string | undefined;
  private viewKey = {};
  private showing = false;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = runtimeFor(this.ownerDocument);
    const code = this.recordId?.trim().toUpperCase() ?? "";
    if (code !== this.code) this.record.use(code ? runtime : undefined, code ? spoolResource(code) : undefined);
    const snapshot = this.record.value;
    const spool = denied(snapshot) ? null : readValue(snapshot).value;
    if (code !== this.code || runtime.session !== this.session || (this.showing && !spool)) {
      this.viewKey = {};
      this.content.reset();
    }
    this.code = code;
    this.session = runtime.session;
    this.showing = spool !== null;
    this.followSuggestion(runtime, spool);
    if (spool) this.content.arrival(spool, this.editable, this.search ?? "");
  }

  private followSuggestion(runtime: BrowserRuntime, spool: Spool | null) {
    const code = this.editable && spool?.custom && !spool.removed_at ? spool.code : undefined;
    if (this.suggestedCode === code) return;
    this.suggestedCode = code;
    this.suggestion.use(
      code ? runtime : undefined,
      code ? resource(keys.suggestion(code), (context) => getSuggestion(code, context)) : undefined,
    );
  }

  protected override updated() {
    focusArrival(this.querySelector("h1"));
  }

  protected override render() {
    const snapshot = this.record.value;
    const back = this.back();
    if (denied(snapshot))
      return html`${back}<p role="status" aria-label="Spool access required">You do not have access to this spool.</p>`;
    if (snapshot?.status === "not-installed") return html`${back}<p role="status">Filament is not installed.</p>`;
    if (!this.code || (snapshot?.status === "ready" && snapshot.data === null)) {
      return html`${back}<div class="empty filament-spool-detail-empty">
        <h1 tabindex="-1">Spool not found</h1><p>No spool has the code ${this.code}.</p></div>`;
    }
    if (!snapshot || snapshot.status === "loading")
      return html`${back}<p class="quiet filament-spool-detail-note" role="status" aria-label="Loading spool">Loading…</p>`;
    const { value } = readValue(snapshot);
    return html`${back}${snapshot.status === "failed" ? this.failure(value) : nothing}${value ? this.loaded(value) : nothing}`;
  }

  private get editable() {
    return this.session !== null && this.session.access.role !== "guest";
  }

  private loaded(spool: Spool) {
    return keyed(
      this.viewKey,
      html`<div class="filament-spool-detail-content">
      ${this.content.render(spool, this.editable, readValue(this.suggestion.value).value)}</div>`,
    );
  }

  private back() {
    const printers = capabilities().printers && new URLSearchParams(this.search).get("from") === "printers";
    return printers
      ? html`<a class="back filament-spool-detail-back" href=${appHref("/")}>← Printers</a>`
      : link(mySpoolsAddress(), "← My spools", { className: "back filament-spool-detail-back" });
  }

  private failure(spool: Spool | null) {
    return html`${problem(
      spool
        ? "This spool could not be read again. Its details may be out of date."
        : "The spool could not be read. Try again.",
      spool ? "spool_stale" : "spool_unavailable",
      spool ? "Spool detail may be out of date" : "Spool detail unavailable",
    )}
      <button class="pill secondary filament-spool-detail-pill filament-spool-detail-retry"
        type="button" aria-label="Retry spool detail" @click=${this.retry}>Try again</button>`;
  }

  private retry() {
    this.record.retry();
  }
}

function denied(snapshot: ResourceController<Spool | null>["value"]) {
  if (snapshot?.status === "signed-out") return true;
  return (
    snapshot?.status === "failed" &&
    (snapshot.error instanceof SignedOut ||
      (snapshot.error instanceof SpoolReadError && (snapshot.error.status === 401 || snapshot.error.status === 403)))
  );
}

export const element = FilamentSpoolDetail;
