import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import { SampleReadError, type SampleRecordData, type SampleRecordId, sampleRecord } from "../../record-data";
import "./record.css";

class SampleRecord extends LitElement {
  static override properties = {
    recordId: { attribute: "record-id" },
    runtime: { attribute: false },
  };

  declare recordId: SampleRecordId | null | undefined;
  declare runtime: BrowserRuntime | undefined;
  private readonly record = new ResourceController<SampleRecordData | null>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (changes.has("recordId") || changes.has("runtime")) {
      const { recordId, runtime, ownerDocument } = this;
      this.record.use(
        recordId ? (runtime ?? runtimeFor(ownerDocument)) : undefined,
        recordId ? sampleRecord(recordId) : undefined,
      );
    }
  }

  private retry() {
    this.record.retry();
  }

  private select() {
    this.dispatchEvent(
      new CustomEvent("sample-record-selected", { bubbles: true, detail: { recordId: this.recordId } }),
    );
  }

  protected override render() {
    const value = this.record.value;
    switch (value?.status) {
      case "loading":
        return html`<p role="status" aria-label="Loading record">Loading record…</p>`;
      case "signed-out":
        return signedOut();
      case "ready":
        return this.answer(value.data);
      case "not-installed":
        return html`<p role="status" aria-label="Not installed">The sample is not installed.</p>`;
      case "failed":
        if (value.error instanceof SampleReadError && value.error.status === 401) return signedOut();
        return html`<p role="alert">${value.data ? "This record may be out of date." : "The sample record is unavailable."}</p>
          <button type="button" @click=${this.retry}>Try again</button>
          ${value.data && this.answer(value.data)}`;
      case undefined:
        return this.answer(null);
      default:
        return value satisfies never;
    }
  }

  private answer(data: SampleRecordData | null) {
    return data
      ? html`<h2>${data.name}</h2><button type="button" @click=${this.select}>Select sample</button>`
      : html`<p role="status" aria-label="No record">No sample record.</p>`;
  }
}

function signedOut() {
  return html`<p role="status" aria-label="Signed out">Sign in to see this record.</p>`;
}

export { SampleRecord as element };
