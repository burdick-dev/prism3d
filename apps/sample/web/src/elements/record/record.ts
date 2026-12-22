import type { SampleApi, SampleRecordId, SampleResult } from "@prism3d/shared/sample-api";
import { html, LitElement } from "lit";
import manifest from "../../../manifest.json";
import "./record.css";

type View = SampleResult | { readonly status: "loading" };

class SampleRecord extends LitElement {
  static override properties = {
    recordId: { attribute: "record-id" },
    api: { attribute: false },
    view: { state: true },
  };

  declare recordId: SampleRecordId | null | undefined;
  declare api: SampleApi | undefined;
  declare private view: View;
  private read: AbortController | undefined;

  constructor() {
    super();
    this.view = { status: "empty" };
  }

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    // Reconnects need a new read even if both public inputs are unchanged.
    this.requestUpdate("recordId");
  }

  override disconnectedCallback() {
    this.read?.abort();
    super.disconnectedCallback();
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (this.isConnected && (changes.has("recordId") || changes.has("api"))) void this.load();
  }

  private async load() {
    this.read?.abort();
    const { api, recordId } = this;
    if (!api || !recordId) {
      this.view = { status: "empty" };
      return;
    }
    const request = new AbortController();
    this.read = request;
    this.view = { status: "loading" };
    const result = await api.read(recordId, request.signal).catch((): SampleResult => ({ status: "failed" }));
    if (!request.signal.aborted && recordId === this.recordId && api === this.api) this.view = result;
  }

  private select() {
    this.dispatchEvent(
      new CustomEvent("sample-record-selected", { bubbles: true, detail: { recordId: this.recordId } }),
    );
  }

  protected override render() {
    switch (this.view.status) {
      case "ready":
        return html`<h2>${this.view.name}</h2><button type="button" @click=${this.select}>Select sample</button>`;
      case "loading":
        return html`<p role="status" aria-label="Loading record">Loading record…</p>`;
      case "empty":
        return html`<p role="status" aria-label="No record">No sample record.</p>`;
      case "signed-out":
        return html`<p role="status" aria-label="Signed out">Sign in to see this record.</p>`;
      case "failed":
        return html`<p role="alert">The sample record is unavailable.</p>
          <button type="button" @click=${this.load}>Try again</button>`;
      default:
        return this.view satisfies never;
    }
  }
}

const [published] = manifest.elements;
if (!published) throw new Error("The sample app's manifest publishes no element");
customElements.define(published.tag, SampleRecord);
