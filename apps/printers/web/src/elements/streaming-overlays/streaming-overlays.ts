import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues, type TemplateResult } from "lit";
import {
  createLink,
  type Lifetime,
  OverlayError,
  type OverlayPrinter,
  type OverlayToken,
  overlayPrinters,
  overlayTokens,
  revokeToken,
} from "../../settings/overlay-api";
import {
  defaultOverlay,
  fieldLabels,
  type OverlayOptions,
  outputSize,
  overlayUrl,
} from "../../settings/overlay-options";
import { answer, banner, SettingsElement, SettingsModal, settingsHeading } from "../../settings/view";
import { playCamera } from "./camera-preview";
import { controls, overlaySelect } from "./controls";
import { graphics } from "./graphics";
import "./streaming-overlays.css";

const expires: Record<Lifetime, string> = { 1: "1 hour", 24: "24 hours", 720: "30 days", 8760: "1 year" };
const lifetimes = [1, 24, 720, 8760] as const;
type Creating = { printer: OverlayPrinter; options: OverlayOptions; label: string; hours: Lifetime };
type Issued = { url: string; description: string };
type Tab = "builder" | "tokens";
type Dialog = "output" | "create" | "revoke";

function lifetimeLabel(seconds: number) {
  const [size, unit] = seconds > 86400 ? [86400, "day"] : seconds > 3600 ? [3600, "hour"] : [60, "minute"];
  const count = Math.ceil(seconds / size);
  return `${count} ${unit}${count === 1 ? "" : "s"} left`;
}

function hasSharedCamera(printer: OverlayPrinter) {
  const { camera } = printer;
  return !!camera && !camera.buddy && camera.kind !== "unsupported";
}

class PrintersStreamingOverlays extends SettingsElement {
  private readonly fleet = new ResourceController<OverlayPrinter[]>(this);
  private readonly tokens = new ResourceController<OverlayToken[]>(this);
  private readonly modal = new SettingsModal(this);
  private tab: Tab = "builder";
  private options = defaultOverlay;
  private source = "";
  private playing = false;
  private cameraKey = "";
  private cameraHost: HTMLElement | undefined;
  private stopCamera: (() => void) | undefined;
  private cameraStatus: Parameters<Parameters<typeof playCamera>[4]>[0] | undefined;
  private timer: ReturnType<typeof setInterval> | undefined;
  private dialog: Dialog | undefined;
  private creating: Creating | undefined;
  private revoking: OverlayToken | undefined;
  private issued: Issued | undefined;
  private focusIssued = false;
  private notice = "";
  private pending = false;
  private conflict = false;
  private failed = false;
  private subscribed = false;
  private tokenSubscribed = false;
  private visit = 0;
  private sourceIdentity = "";
  private authReported = false;

  private get active() {
    return this.admin && !!this.settings?.visible && !!this.settings.installed.some(({ id }) => id === "printers");
  }

  private get printer() {
    const fleet = answer(this.fleet.value);
    return fleet?.find(({ id }) => id === this.source) ?? fleet?.[0];
  }

  override disconnectedCallback() {
    this.reset();
    clearInterval(this.timer);
    this.timer = undefined;
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (
      (changed.has("settings") && this.sessionChanged(changed.get("settings"))) ||
      (!this.active && this.subscribed)
    ) {
      this.reset();
    }
    const active = this.active;
    if (active !== this.subscribed) {
      this.subscribed = active;
      this.fleet.use(active ? this.runtime : undefined, active ? overlayPrinters : undefined);
    }
    this.watchTokens(active && this.tab === "tokens");
    const printer = this.printer;
    const identity = printer ? JSON.stringify([printer.id, printer.overlay_revision]) : "";
    if (this.sourceIdentity !== identity) {
      this.sourceIdentity = identity;
      this.playing = false;
    }
  }

  private watchTokens(active: boolean) {
    if (active === this.tokenSubscribed) return;
    this.tokenSubscribed = active;
    this.tokens.use(active ? this.runtime : undefined, active ? overlayTokens : undefined);
    clearInterval(this.timer);
    this.timer = active ? setInterval(() => this.requestUpdate(), 30000) : undefined;
  }

  protected override updated() {
    for (const read of [this.fleet.value, this.tokens.value]) {
      if (read?.status === "failed") this.checkAuth(read.error);
    }
    if (this.focusIssued) {
      this.focusIssued = false;
      this.querySelector<HTMLElement>("[data-issued-heading]")?.focus();
    }
    this.syncPlayback();
  }

  private reset() {
    this.visit += 1;
    this.tab = "builder";
    this.options = defaultOverlay;
    this.playing = this.pending = this.authReported = false;
    this.source = "";
    this.issued = this.dialog = this.creating = this.revoking = undefined;
    this.notice = "";
    this.stopPlayback();
  }

  private pickTab(tab: Tab, focus = false) {
    if (this.tab !== tab) {
      this.tab = tab;
      this.playing = false;
      this.issued = undefined;
      this.requestUpdate();
    }
    if (focus) this.querySelector<HTMLElement>(`[data-overlay-tab="${tab}"]`)?.focus();
  }

  private moveTab(event: KeyboardEvent, tab: Tab) {
    let next: Tab;
    switch (event.key) {
      case "Home":
        next = "builder";
        break;
      case "End":
        next = "tokens";
        break;
      case "ArrowLeft":
      case "ArrowRight":
        next = tab === "builder" ? "tokens" : "builder";
        break;
      default:
        return;
    }
    event.preventDefault();
    this.pickTab(next, true);
  }

  private tabs() {
    return html`<div class="overlay-tabs printers-streaming-overlays-tabs">
      <div class="printers-streaming-overlays-tab-list" role="tablist" aria-label="Streaming overlays">
        ${(["builder", "tokens"] as const).map(
          (tab) => html`
          <button type="button" class="printers-streaming-overlays-button" role="tab" data-overlay-tab=${tab} id=${`${this.uid}-${tab}`}
            aria-controls=${this.uid} aria-selected=${this.tab === tab ? "true" : "false"} tabindex=${this.tab === tab ? 0 : -1}
            @click=${() => this.pickTab(tab)} @keydown=${(e: KeyboardEvent) => this.moveTab(e, tab)}>
            ${tab === "builder" ? "Overlay builder" : "Overlay tokens"}</button>
        `,
        )}
      </div>
      ${
        this.tab === "tokens"
          ? html`<button type="button" class="printers-streaming-overlays-button" @click=${() => {
              this.options = defaultOverlay;
              this.source = "";
              this.pickTab("builder", true);
            }}>New overlay</button>`
          : nothing
      }
    </div>`;
  }

  private patch(patch: Partial<OverlayOptions>) {
    this.issued = undefined;
    if (patch.video !== undefined && patch.video !== this.options.video) this.playing = false;
    this.options = { ...this.options, ...patch };
    this.requestUpdate();
  }

  private stopPlayback() {
    this.stopCamera?.();
    this.stopCamera = this.cameraHost = undefined;
    this.cameraStatus = undefined;
  }

  private syncPlayback() {
    const printer = this.printer;
    const host = this.querySelector<HTMLElement>("[data-preview-camera]");
    if (!host || !printer || !this.playing) {
      this.stopPlayback();
      return;
    }
    const base = this.runtime.apiBase("printers");
    if (!base) return;
    const key = JSON.stringify([
      printer.id,
      printer.camera?.kind,
      printer.camera?.revision ?? printer.camera?.orientation?.revision,
      printer.camera?.shown,
      printer.camera_rotation,
      this.options.fps,
    ]);
    if (host === this.cameraHost && key === this.cameraKey) return;
    this.stopPlayback();
    this.cameraHost = host;
    this.cameraKey = key;
    this.stopCamera = playCamera(host, printer, base, this.options.fps, (status) => {
      this.cameraStatus = status;
      this.requestUpdate();
    });
  }

  private frame(printer: OverlayPrinter, options: OverlayOptions) {
    const playing = options.video && this.playing;
    return html`<div class="overlay-frame printers-streaming-overlays-frame" data-layout=${options.layout}>
      ${graphics(printer, options, playing ? html`<div class="overlay-media printers-streaming-overlays-media" data-preview-camera></div>` : nothing)}
      ${
        playing && this.cameraStatus !== "live"
          ? html`<div class="printers-streaming-overlays-camera-status">
        ${
          this.cameraStatus === "waiting"
            ? html`<p role="status">Waiting for a new frame…</p>`
            : this.cameraStatus === "unreachable" || this.cameraStatus === "unplayable"
              ? html`
          <p role="alert">${this.cameraStatus === "unplayable" ? "This browser can't play the camera's video." : "The camera could not be reached."}</p>
          <button type="button" class="secondary" @click=${() => {
            this.stopPlayback();
            this.requestUpdate();
          }}>Try again</button>
        `
              : html`<p role="status">Connecting to the camera…</p>`
        }
      </div>`
          : nothing
      }
    </div>`;
  }

  private openDialog(dialog: Dialog, opener: EventTarget | null) {
    this.modal.remember(opener);
    this.dialog = dialog;
    this.failed = this.conflict = false;
    this.requestUpdate();
  }

  private closeDialog() {
    if (this.pending) return;
    this.creating = this.revoking = this.dialog = undefined;
    this.requestUpdate();
  }

  private modalView(name: string, css: string, contents: TemplateResult) {
    const id = `${this.uid}-dialog`;
    return html`<dialog class=${`dialog printers-settings-dialog printers-streaming-overlays-dialog ${css}`} aria-labelledby=${id}
      @cancel=${(e: Event) => {
        e.preventDefault();
        this.closeDialog();
      }}>
      <div class="dialog-body printers-streaming-overlays-dialog-body">
        <h2 class="printers-streaming-overlays-dialog-title" id=${id} tabindex="-1" data-modal-focus=${name}>${name}</h2>
        ${contents}
      </div>
    </dialog>`;
  }

  private preview(printer: OverlayPrinter, options: OverlayOptions) {
    const empty = !options.video && !options.fields.length;
    const frame = this.frame(printer, options);
    return html`<section class="settings-card settings-page-card overlay-preview printers-streaming-overlays-stack">
      <header class="settings-heading-row settings-page-heading-row">
        <h2 class="settings-page-card-title">Preview</h2>
        ${
          options.video
            ? html`<button type="button" class="link" @click=${() => {
                this.playing = !this.playing;
                this.requestUpdate();
              }}>${this.playing ? "Hide preview" : "Show preview"}</button>`
            : nothing
        }
      </header>
      ${
        this.dialog === "output"
          ? this.modalView(
              "View output",
              "overlay-output printers-streaming-overlays-output",
              html`
        ${frame}<div class="actions printers-streaming-overlays-actions">
          <button type="button" class="printers-streaming-overlays-button" @click=${this.closeDialog}>Close</button>
        </div>
      `,
            )
          : frame
      }
      <p class="quiet">${outputSize(options)}</p>
      <div class="overlay-choices printers-streaming-overlays-choices">
        <button type="button" class="secondary printers-streaming-overlays-button" @click=${(e: Event) =>
          this.openDialog("output", e.currentTarget)}>View output</button>
        <button type="button" class="printers-streaming-overlays-button" ?disabled=${empty} @click=${(e: Event) => {
          this.creating = { printer, options, label: "", hours: 24 };
          this.openDialog("create", e.currentTarget);
        }}>Create OBS link</button>
      </div>
      ${empty ? html`<p class="hint">Include camera video or select at least one shared detail.</p>` : nothing}
    </section>`;
  }

  private checkAuth(error: unknown) {
    if (!(error instanceof OverlayError) || error.status !== 401 || this.authReported) return;
    this.authReported = true;
    this.signIn();
  }

  private async issue(draft: Creating, details: string[]) {
    const { printer, options, hours } = draft;
    const label = draft.label.trim();
    if (this.pending || this.conflict || !printer.overlay_revision || !details.length || !label) return;
    this.pending = true;
    this.failed = false;
    const visit = this.visit;
    this.requestUpdate();
    try {
      let token: string | undefined;
      await this.runtime.mutate(
        createLink((value) => {
          token = value;
        }),
        {
          printer_id: printer.id,
          revision: printer.overlay_revision,
          label,
          video: options.video,
          fields: options.fields,
          lifetime_hours: hours,
        },
      );
      if (visit !== this.visit || !token || !this.settings) return;
      this.issued = {
        url: overlayUrl(this.settings.returnUrl, options, token),
        description: `${printer.name} · ${label} · Expires in ${expires[hours]} · ${details.join(" · ")}`,
      };
      this.notice = "";
      this.focusIssued = true;
      this.pending = false;
      this.closeDialog();
    } catch (error) {
      if (visit !== this.visit) return;
      this.checkAuth(error);
      this.pending = false;
      this.conflict = error instanceof OverlayError && error.status === 409;
      this.failed = true;
      if (this.conflict) this.fleet.retry();
      this.requestUpdate();
    }
  }

  private creation(draft: Creating) {
    const { printer, options } = draft;
    const details: string[] = options.fields.map((field) => fieldLabels[field]);
    if (options.video) details.unshift("Camera video");
    const disabled =
      this.pending || this.conflict || !draft.label.trim() || !details.length || !printer.overlay_revision;
    return this.modalView(
      "Create OBS link",
      "overlay-create",
      html`
      <p>${printer.name} · ${outputSize(options)}</p>
      <form class="printers-streaming-overlays-stack printers-streaming-overlays-form" @submit=${(e: Event) => {
        e.preventDefault();
        if (!disabled) void this.issue(draft, details);
      }}>
        <label class="printers-streaming-overlays-field">Label
          <input class="printers-streaming-overlays-input" maxlength="60" .value=${draft.label}
            ?disabled=${this.pending} @input=${(e: Event) => {
              if (e.currentTarget instanceof HTMLInputElement) draft.label = e.currentTarget.value;
              this.requestUpdate();
            }}>
        </label>
        ${overlaySelect(
          "Expires after",
          draft.hours,
          lifetimes.map((hour) => [hour, expires[hour]]),
          (value) => {
            const hour = lifetimes.find((item) => String(item) === value);
            if (hour) {
              draft.hours = hour;
              this.requestUpdate();
            }
          },
          this.pending,
        )}
        <div><strong>Anyone with the link can see</strong>
          <p>${details.length ? `${details.join(" · ")}. No controls or other printers.` : "Nothing selected."}</p>
        </div>
        ${
          this.failed
            ? this.conflict
              ? banner(
                  "The printer or camera changed. Cancel and check the preview before creating a new link.",
                  "printer_changed",
                )
              : banner("Could not confirm creation. Check Overlay tokens before trying again.", "unconfirmed")
            : nothing
        }
        <div class="overlay-choices printers-streaming-overlays-choices">
          <button type="button" class="secondary printers-streaming-overlays-button" ?disabled=${this.pending} @click=${this.closeDialog}>Cancel</button>
          <button type="submit" class="printers-streaming-overlays-button" ?disabled=${disabled}>
            ${this.pending ? "Creating…" : "Create link"}
          </button>
        </div>
      </form>
    `,
    );
  }

  private async copy() {
    const input = this.querySelector<HTMLInputElement>("[data-obs-url]");
    if (!input) return;
    try {
      const clipboard = this.ownerDocument.defaultView?.navigator.clipboard;
      if (!clipboard) throw new Error("Clipboard unavailable");
      await clipboard.writeText(input.value);
      if (!input.isConnected) return;
      this.notice = "URL copied.";
    } catch {
      if (!input.isConnected) return;
      input.focus();
      input.select();
      this.notice = "Could not copy automatically. Copy the selected URL instead.";
    }
    this.requestUpdate();
  }

  private browserSource(link: Issued) {
    return html`<section class="settings-card settings-page-card overlay-link printers-streaming-overlays-stack">
      <h2 class="settings-page-card-title" tabindex="-1" data-issued-heading>Browser source</h2>
      <p class="quiet">Copy this URL into OBS now. It’s shown only once. Anyone with this link can view it.</p>
      <p>${link.description}</p>
      <input class="printers-streaming-overlays-input" data-obs-url aria-label="OBS URL" readonly autocomplete="off"
        .value=${link.url} @focus=${(e: Event) => {
          if (e.currentTarget instanceof HTMLInputElement) e.currentTarget.select();
        }}>
      <div class="actions printers-streaming-overlays-actions">
        <button type="button" class="printers-streaming-overlays-button" @click=${this.copy}>Copy URL</button>
        <a class="printers-streaming-overlays-button" href=${link.url} rel="noopener noreferrer" target="_blank">Open overlay</a>
        <button type="button" class="link" @click=${() => {
          this.issued = undefined;
          this.requestUpdate();
        }}>Done</button>
      </div>
      ${this.notice ? html`<p role="status">${this.notice}</p>` : nothing}
    </section>`;
  }

  private builder(printer: OverlayPrinter, fleet: OverlayPrinter[]) {
    const hasCamera = hasSharedCamera(printer);
    const options = { ...this.options, video: this.options.video && hasCamera };
    return html`<div class="overlay-builder printers-streaming-overlays-builder">
      ${this.preview(printer, options)}
      ${controls({
        printer,
        printers: fleet,
        hasCamera,
        options,
        change: (patch) => this.patch(patch),
        select: (id) => {
          this.source = id;
          this.playing = false;
          this.issued = undefined;
          this.requestUpdate();
        },
      })}
      ${this.dialog === "create" && this.creating ? this.creation(this.creating) : nothing}
      ${this.issued ? this.browserSource(this.issued) : nothing}
    </div>`;
  }

  private async revoke(token: OverlayToken) {
    if (this.pending) return;
    const visit = this.visit;
    this.pending = true;
    this.failed = false;
    this.requestUpdate();
    try {
      await this.runtime.mutate(revokeToken, token.id);
      if (visit !== this.visit) return;
      this.pending = false;
      this.closeDialog();
    } catch (error) {
      if (visit !== this.visit) return;
      this.checkAuth(error);
      this.pending = false;
      this.failed = true;
      this.requestUpdate();
    }
  }

  private tokenList(printers: OverlayPrinter[]) {
    const read = this.tokens.value;
    const tokens = answer(read);
    const printerName = (token: OverlayToken) =>
      printers.find(({ id }) => id === token.printer_id)?.name ?? "Unknown printer";
    const revoking = this.dialog === "revoke" ? this.revoking : undefined;
    return html`<section class="settings-card settings-page-card overlay-tokens printers-streaming-overlays-tokens">
      ${settingsHeading("Overlay tokens", undefined, undefined, "Read-only links · one printer per link")}
      ${
        read?.status === "failed"
          ? html`
        ${banner("Could not read overlay tokens. Any tokens shown may be out of date.", "read_failed")}
        <button type="button" class="secondary printers-streaming-overlays-button" @click=${() => this.tokens.retry()}>Try again</button>
      `
          : !tokens
            ? html`<p role="status">Loading overlay tokens…</p>`
            : nothing
      }
      ${tokens?.length === 0 ? html`<p>No overlay tokens yet.</p>` : nothing}
      ${tokens?.map((token) => {
        const seconds = token.expires_at - Date.now() / 1000;
        const inactive = token.revoked ? "Revoked" : seconds <= 0 ? "Expired" : null;
        return html`<article class="overlay-token printers-streaming-overlays-token">
          <div><strong>${token.label}</strong><p class="quiet">${printerName(token)} · ${inactive ?? lifetimeLabel(seconds)}</p></div>
          ${
            !inactive
              ? html`<button type="button" class="secondary printers-streaming-overlays-button"
            aria-label=${`Revoke ${token.label}`} @click=${(e: Event) => {
              this.revoking = token;
              this.openDialog("revoke", e.currentTarget);
            }}>Revoke</button>`
              : nothing
          }
        </article>`;
      })}
      ${
        revoking
          ? this.modalView(
              "Revoke overlay token?",
              "overlay-revoke",
              html`
        <p>Stop sharing ${printerName(revoking)} through “${revoking.label}”? Existing viewers will lose access.</p>
        ${this.failed ? banner("Could not revoke this link. Try again.", "revoke_failed") : nothing}
        <div class="actions printers-streaming-overlays-actions">
          <button type="button" class="secondary printers-streaming-overlays-button" ?disabled=${this.pending} @click=${this.closeDialog}>Cancel</button>
          <button type="button" class="danger printers-streaming-overlays-button" ?disabled=${this.pending}
            @click=${() => this.revoke(revoking)}>${this.pending ? "Revoking…" : "Revoke link"}</button>
        </div>
      `,
            )
          : nothing
      }
    </section>`;
  }

  protected override render() {
    if (!this.active) return nothing;
    const href = this.href("/settings?category=printers");
    const read = this.fleet.value;
    const fleet = answer(read);
    const printer = this.printer;
    return html`<div class="streaming-overlays printers-streaming-overlays-page">
      <p class="overlay-path printers-streaming-overlays-path">Settings / <a class="printers-streaming-overlays-back"
        href=${href} @click=${(e: MouseEvent) => {
          if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
          e.preventDefault();
          this.settings?.navigate(href);
        }}>Printers</a></p>
      <header class="settings-heading-row settings-page-heading-row">
        <h1 class="printers-streaming-overlays-title">Streaming overlays</h1><span class="settings-scope settings-page-scope">Workshop</span>
      </header>
      ${this.tabs()}
      ${
        read?.status === "failed"
          ? html`<div class="overlay-failure printers-streaming-overlays-failure">
        ${banner("Could not read the printers. Any printers shown may be out of date.")}
        <button type="button" class="secondary printers-streaming-overlays-button" @click=${() => this.fleet.retry()}>Try again</button>
      </div>`
          : nothing
      }
      <div id=${this.uid} role="tabpanel" aria-labelledby=${`${this.uid}-${this.tab}`}>
        ${
          this.tab === "tokens"
            ? this.tokenList(fleet ?? [])
            : printer && fleet
              ? this.builder(printer, fleet)
              : read?.status !== "failed"
                ? html`<p role="status">${fleet ? "Add a printer to create an overlay." : "Loading printers…"}</p>`
                : nothing
        }
      </div>
    </div>`;
  }
}

export { PrintersStreamingOverlays as element };
