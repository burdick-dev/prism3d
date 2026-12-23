import type { ReadValue } from "@prism3d/shared/runtime";
import { html } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { connectModel } from "../../../fleet-data/fleet-printer";
import type { PrinterModel } from "../../../fleet-data/printers";
import { type PrusaPrinter, prusaFleetResource } from "../../../fleet-data/prusa-fleet";
import { printersOwner, printersResource } from "../../../fleet-data/resources";
import type { EditorHost } from "../local";
import { locationMaxLength, notices } from "../local-api";
import { typeOf } from "../printer-types";
import { post, record, responseBody, write } from "../requests";
import { answer, banner, button, checked, field, formOf, type Problem } from "../view";

type Details = { address: string; model: PrinterModel; name: string; location: string | null };
type Step = { kind: "edit"; details?: Details } | { kind: "review"; details: Details; token: string; consent: boolean };

const conflicts = new Map([
  [
    "prusa_cloud_identity_missing",
    "Prusa Connect couldn’t identify this printer. Refresh the printer in your fleet before trying again.",
  ],
  [
    "prusa_local_identity_missing",
    "PrusaLink couldn’t identify this printer. Check the address and the printer’s firmware.",
  ],
  ["prusa_identity_mismatch", "PrusaLink and Prusa Connect reported different printers. Check the local address."],
  ["prusalink_ambiguous", "Multiple workshop printers report the same hardware. Resolve the duplicate before linking."],
  ["prusalink_address_in_use", "This address is already in use. Check the workshop’s printer list."],
]);
const lost = { code: "lost", message: notices.lost };

function refusal(status: number, code: unknown): Problem {
  if (status === 409) {
    const message = typeof code === "string" ? conflicts.get(code) : undefined;
    return typeof code === "string" && message
      ? { code, message }
      : {
          code: "prusa_changed",
          message: "The Prusa connection may have changed. Close this dialog and refresh the printer list.",
        };
  }
  if (status === 502 && code === "prusalink_auth")
    return {
      code,
      message:
        "Check the PrusaLink API key. If the printer does not support Digest authentication, use an HTTPS address.",
    };
  if (status === 502)
    return {
      code: "prusalink_unreachable",
      message: "Couldn’t reach PrusaLink. Check the address and make sure the printer is online.",
    };
  if (status === 401) return { code: "signed_out", message: notices.signedOut };
  if (status === 403)
    return { code: "admin_required", message: "You need workshop admin access to add a local printer." };
  if (status === 422)
    return { code: "invalid", message: "Go back and check the address, API key, model and shared details." };
  return { code: "failed", message: notices.failed };
}

export class AddLocalPrusa {
  private readonly visit = new AbortController();
  private step: Step = { kind: "edit" };
  private problem: Problem | undefined;
  private busy = false;

  constructor(
    private readonly host: EditorHost,
    private readonly printer: PrusaPrinter,
  ) {}

  dispose() {
    this.visit.abort();
    this.step = { kind: "edit" };
  }

  private async connect() {
    const { step, printer, host } = this;
    if (step.kind !== "review" || !step.consent || this.busy) return;
    this.busy = true;
    this.problem = undefined;
    host.update();
    const session = host.runtime.session;
    let failed: Problem | null;
    try {
      failed = await addLocal(host, printer, step, this.visit.signal);
    } catch {
      failed = lost;
    }
    if (this.visit.signal.aborted || host.runtime.session !== session) return;
    this.busy = false;
    if (!failed) return host.close();
    this.step = { ...step, consent: false };
    this.problem = failed;
    host.update();
  }

  private back = () => {
    if (this.busy || this.step.kind !== "review") return;
    this.step = { kind: "edit", details: this.step.details };
    this.problem = undefined;
    this.host.update();
  };

  render(models: ReadValue<PrinterModel[]> | undefined) {
    const { step, host, busy } = this;
    const reviewing = step.kind === "review";
    const title = reviewing ? "Share with the workshop?" : "Add PrusaLink";
    const catalog = answer(models)?.filter((model) => model.protocol === "prusalink");
    return html`<dialog class="printers-editor-dialog" aria-labelledby=${`${host.id}-dialog-title`}
      @cancel=${(event: Event) => {
        event.preventDefault();
        if (!busy) host.close();
      }}>
      <h2 class="printers-editor-panel-title" id=${`${host.id}-dialog-title`} data-pe-focus=${title} tabindex="-1">${title}</h2>
      ${
        reviewing
          ? html`${sharingPreview(step.details)}
        <label class="printers-editor-check-label"><input class="printers-editor-check" type="checkbox" .checked=${step.consent} ?disabled=${busy}
          @change=${(event: Event) => {
            this.step = { ...step, consent: checked(event) };
            host.update();
          }}>Share this printer with the workshop</label>`
          : this.fields(catalog, models?.status === "loading" || !models)
      }
      ${banner(this.problem)}
      <div class="printers-editor-actions">
        ${button("Cancel", () => host.close(), busy)}
        ${
          reviewing
            ? html`${button("Back", this.back, busy)}
            ${button(busy ? "Connecting…" : "Connect and share", () => void this.connect(), busy || !step.consent, "primary")}`
            : html`<button class="printers-editor-button" type="submit" form=${`${host.id}-local-form`}
            ?disabled=${!catalog?.length}>Review sharing</button>`
        }
      </div>
    </dialog>`;
  }

  private fields(catalog: PrinterModel[] | undefined, loading: boolean) {
    if (loading && !catalog)
      return html`<p class="printers-editor-hint" role="status" data-state="loading">Loading PrusaLink models…</p>`;
    if (!catalog?.length)
      return banner({
        code: "models_unavailable",
        message: "PrusaLink models are unavailable. Reload the page and try again.",
      });
    const { host, step, printer } = this;
    const initial = step.details;
    const match = initial?.model.id ?? connectModel(printer.model, catalog).id;
    const selected = catalog.find(({ id }) => id === match);
    const type = typeOf("prusalink");
    return html`<p class="printers-editor-hint">Use HTTPS where available. A bare address uses unencrypted HTTP with Digest
      authentication. Only use a trusted network.</p>
      <form class="printers-editor-flow" id=${`${host.id}-local-form`} method="dialog" autocomplete="off"
        @submit=${(event: Event) => this.review(event, catalog)}>
        ${field(host.id, { label: "Address", name: "address", required: true, initial: initial?.address, ...type?.address })}
        ${field(host.id, { label: "PrusaLink API key", name: "token", secret: true, required: true, hint: type?.key.hint })}
        <label class="printers-editor-field">Model
          <select class="printers-editor-input" name="model" required>
            ${keyed(
              selected?.id,
              html`<option value="" disabled ?selected=${!selected}>Choose a model</option>
              ${catalog.map(({ id, name }) => html`<option value=${id} ?selected=${selected?.id === id}>${name}</option>`)}`,
            )}
          </select>
        </label>
        ${field(host.id, { label: "Shared name", name: "name", required: true, maxlength: 256, initial: initial?.name })}
        ${field(host.id, { label: "Shared location (optional)", name: "location", maxlength: locationMaxLength, initial: initial?.location ?? "" })}
      </form>`;
  }

  private review(event: Event, catalog: readonly PrinterModel[]) {
    const form = formOf(event);
    if (!form || this.busy || !form.reportValidity()) return;
    const fields = new FormData(form);
    const read = (key: string) => String(fields.get(key) ?? "").trim();
    const address = read("address");
    const token = read("token");
    const name = read("name");
    const model = catalog.find(({ id }) => id === read("model"));
    if (!address || !token || !name || !model) {
      this.problem = { code: "invalid", message: "Enter the address, API key and shared name, and choose a model." };
    } else {
      this.problem = undefined;
      this.step = {
        kind: "review",
        details: { address, model, name, location: read("location") || null },
        token,
        consent: false,
      };
    }
    this.host.update();
  }
}

function sharingPreview({ name, model, location }: Details) {
  return html`<dl class="printers-editor-share-details">
    <dt>Name</dt><dd class="printers-editor-share-value">${name}</dd>
    <dt>Model</dt><dd class="printers-editor-share-value">${model.name}</dd>
    <dt>Location</dt><dd class="printers-editor-share-value">${location ?? "No location"}</dd>
  </dl>
  <p class="printers-editor-hint">Everyone in the workshop, including guests in open workshops, can see these details, the local address,
    printer status and jobs. Workshop permissions determine who can control the printer.</p>
  <p class="printers-editor-hint">Your Prusa Connect account and any Buddy3D camera feed stay private.</p>
  <p class="printers-editor-hint">Prism3D checks that both connections identify the same printer before sharing it.</p>`;
}

function addLocal(
  host: EditorHost,
  { id, account_id, revision }: PrusaPrinter,
  step: Extract<Step, { kind: "review" }>,
  signal: AbortSignal,
) {
  const { address, model, name, location } = step.details;
  const body = {
    id,
    account_id,
    revision,
    address,
    token: step.token,
    model: model.id,
    name,
    location,
    share_with_workshop: true,
  };
  return write(
    host.runtime,
    printersOwner,
    ["prusa-printer", id],
    signal,
    async (context) => {
      const response = await post(context, "prusa-connect/add-local", body, true);
      const data = await responseBody(response);
      if (!response.ok) return refusal(response.status, data["code"] ?? record(data["error"])["code"]);
      const local = data["id"];
      return (response.status === 200 || response.status === 201) && typeof local === "string" && local.trim()
        ? null
        : lost;
    },
    (problem, _, cache) => {
      if (!problem) cache.invalidate(printersResource.key, prusaFleetResource.key);
    },
  );
}
