import { type Mutation, type ReadValue, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues, type TemplateResult } from "lit";
import {
  type CameraPreferences,
  cameraFeedLimits,
  cameraFrameRates,
  cameraModes,
  cameraPreferences,
  cameraSnapshotIntervals,
  type FleetLayout,
  type FleetPreference,
  fleetLayouts,
  fleetPreference,
  type Policy,
  ReadbackFailed,
  recordingPolicy,
  SettingUnavailable,
  saveCamera,
  saveFleet,
  savePolicy,
  thresholds,
} from "../../settings/preferences";
import { answer, available, banner, SettingsElement, SettingsModal, settingsHeading } from "../../settings/view";
import "./settings.css";

function omitted<T>(value: ReadValue<T | null> | undefined) {
  return !available(value) || (value?.status === "failed" && value.error instanceof SettingUnavailable);
}

function choices<T extends string>(entries: Record<T, string>) {
  return Object.entries(entries).map(([id, label]) => html`<option value=${id}>${label}</option>`);
}

function numberChoices(values: readonly number[], label: (n: number) => string | number) {
  return values.map((n) => html`<option value=${n}>${label(n)}</option>`);
}

function settingSelect(
  label: string,
  current: string | number,
  options: TemplateResult[],
  change: (value: string) => void,
  disabled: boolean,
  hint?: string,
) {
  return html`<label class="printers-settings-row">${label}<select class="printers-settings-select"
    aria-describedby=${hint ?? nothing}
    data-current=${current}
    ?disabled=${disabled}
    @change=${(e: Event) => change((e.currentTarget as HTMLSelectElement).value)}
  >${options}</select></label>`;
}

type Key = "fleet" | "camera" | "policy";
type Feedback = { code: string; text: string };
type Edit = { pending?: boolean; verify?: boolean; feedback?: Feedback };

const help =
  "The view a new visit to Printers starts in. Cards, Compact and Cameras are always available on Printers, and switching there never changes this default.";

class PrintersSettings extends SettingsElement {
  private readonly fleet = new ResourceController<FleetPreference | null>(this);
  private readonly cameras = new ResourceController<CameraPreferences | null>(this);
  private readonly policy = new ResourceController<Policy | null>(this);
  private readonly modal = new SettingsModal(this);
  private opener: FleetPreference | undefined;
  private edits: Record<Key, Edit> = { fleet: {}, camera: {}, policy: {} };
  private reported: boolean | undefined;
  private reportedBy: typeof this.settings;
  private authReported = false;

  private refreshProfiles = () => {
    this.fleet.retry();
    this.cameras.retry();
  };

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener("focus", this.refreshProfiles);
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener("focus", this.refreshProfiles);
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (!changed.has("settings") || !this.sessionChanged(changed.get("settings"))) return;
    this.edits = { fleet: {}, camera: {}, policy: {} };
    this.opener = undefined;
    this.authReported = false;
    const active = !!this.settings;
    const runtime = active ? this.runtime : undefined;
    this.fleet.use(runtime, active ? fleetPreference : undefined);
    this.cameras.use(runtime, active ? cameraPreferences : undefined);
    this.policy.use(runtime, this.admin ? recordingPolicy : undefined);
  }

  protected override updated() {
    if (!this.settings) return;
    const read = this.policy.value;
    if (read?.status === "failed" && this.signedOut(read.error) && !this.authReported) {
      this.authReported = true;
      this.signIn();
    }
    const reachable = !omitted(this.fleet.value) || !omitted(this.cameras.value) || (this.admin && !omitted(read));
    if (this.reported !== reachable || this.reportedBy?.reportAvailable !== this.settings.reportAvailable) {
      this.reported = reachable;
      this.reportedBy = this.settings;
      this.settings.reportAvailable(reachable);
    }
    // Selects are controlled. Set after options exist, including newly revealed controls.
    for (const select of this.querySelectorAll<HTMLSelectElement>("select[data-current]")) {
      const value = select.dataset["current"];
      if (value !== undefined && select.value !== value) select.value = value;
    }
  }

  private signedOut(error: unknown) {
    return error instanceof SettingUnavailable && error.status === 401;
  }

  private updateEdit(key: Key, edit: Edit) {
    this.edits[key] = edit;
    this.requestUpdate();
  }

  private async save<Input, Output>(
    key: Key,
    mutation: Mutation<Input, Output>,
    input: Input,
    complete: (result: Output) => Feedback | undefined,
    failed: string,
  ) {
    if (this.edits[key].pending || this.edits[key].verify) return;
    const edits = this.edits;
    this.updateEdit(key, { pending: true });
    try {
      const result = await this.runtime.mutate(mutation, input);
      if (this.edits === edits && this.isConnected) {
        const feedback = complete(result);
        this.updateEdit(key, feedback ? { feedback } : {});
      }
    } catch (error) {
      if (this.edits !== edits || !this.isConnected) return;
      this.saveFailed(key, error, failed);
    }
  }

  private saveFailed(key: Key, error: unknown, message: string) {
    if (this.signedOut(error) && key === "policy") this.signIn();
    if (error instanceof ReadbackFailed || error instanceof SettingUnavailable) {
      if (key === "fleet") this.opener = undefined;
      this.updateEdit(key, { verify: true });
    } else {
      this.updateEdit(key, { feedback: { code: "save_failed", text: message } });
    }
  }

  private readError(key: Key, controller: ResourceController<unknown>, message: string) {
    return html`${banner(message, "read_failed")}
      <button type="button" class="secondary" @click=${() => {
        this.updateEdit(key, {});
        controller.retry();
      }}>Try again</button>`;
  }

  private feedback(key: Key) {
    const feedback = this.edits[key].feedback;
    return feedback ? banner(feedback.text, feedback.code) : nothing;
  }

  private profileChanged(name: string): Feedback {
    return { code: "profile_changed", text: `Your signed-in profile changed. Review the ${name} and try again.` };
  }

  private chooseFleet(layout: FleetLayout) {
    const current = this.opener;
    if (!current) return;
    void this.save(
      "fleet",
      saveFleet,
      { current, layout },
      (result) => {
        this.opener = undefined;
        return result.outcome === "profile-changed" ? this.profileChanged("default view") : undefined;
      },
      "Could not save the default view. Try again.",
    );
  }

  private openFleet(current: FleetPreference, e: Event) {
    this.modal.remember(e.currentTarget);
    this.opener = current;
    this.updateEdit("fleet", {});
  }

  private closeFleet() {
    if (this.edits.fleet.pending) return;
    this.opener = undefined;
    this.updateEdit("fleet", {});
  }

  private fleetDialog() {
    const { pending } = this.edits.fleet;
    const id = `${this.uid}-default`;
    return html`<dialog class="dialog printers-settings-dialog fleet-default-dialog" aria-labelledby=${id}
      @cancel=${(e: Event) => {
        e.preventDefault();
        this.closeFleet();
      }}>
      <div class="dialog-body printers-settings-dialog-body">
        <h2 id=${id} class="printers-settings-dialog-title" tabindex="-1" data-modal-focus="default">Default view</h2>
        <p>Choose the view a new visit starts in. Cards, Compact and Cameras are always available on Printers,
          and switching there won’t change this default.</p>
        ${this.feedback("fleet")}
        <div class="fleet-default-options printers-settings-options">${(Object.keys(fleetLayouts) as FleetLayout[]).map(
          (layout) => html`
          <button type="button" class="printers-settings-option" ?disabled=${pending} @click=${() => this.chooseFleet(layout)}>
            ${fleetLayouts[layout]}
          </button>`,
        )}</div>
        <button type="button" class="secondary fleet-default-cancel printers-settings-cancel" ?disabled=${pending}
          @click=${this.closeFleet}>Cancel</button>
      </div>
    </dialog>`;
  }

  private fleetCard() {
    const read = this.fleet.value;
    if (omitted(read)) return nothing;
    const current = answer(read);
    const id = `${this.uid}-fleet`;
    const failed = read?.status === "failed" || this.edits.fleet.verify;
    return html`<section class="settings-card settings-page-card fleet-display-settings" aria-labelledby=${id}>
      ${settingsHeading("Fleet display", "Your profile", id)}
      ${
        failed
          ? this.readError("fleet", this.fleet, "Could not read the default view.")
          : current
            ? html`
        <div class="fleet-default-row printers-settings-row"><span>Default view</span>
          <button type="button" data-modal-opener class="fleet-default-trigger printers-settings-trigger" aria-haspopup="dialog"
            aria-label=${`Default view: ${fleetLayouts[current.layout]}`} aria-describedby=${`${id}-help`}
            ?disabled=${this.edits.fleet.pending} @click=${(e: Event) => this.openFleet(current, e)}>
            ${fleetLayouts[current.layout]}
            <svg class="printers-settings-chevron" viewBox="0 0 16 16" aria-hidden="true" focusable="false"><path d="m4 6 4 4 4-4"></path></svg>
          </button>
        </div>
        <p class="hint fleet-default-help printers-settings-help" id=${`${id}-help`}>${help}</p>
        ${this.opener ? this.fleetDialog() : this.feedback("fleet")}
      `
            : html`<p role="status">Loading the default view…</p>`
      }
    </section>`;
  }

  private editCamera(current: CameraPreferences, patch: Partial<CameraPreferences>) {
    void this.save(
      "camera",
      saveCamera,
      { current, patch },
      (result) => (result.outcome === "profile-changed" ? this.profileChanged("Cameras view settings") : undefined),
      "Could not save the Cameras view settings. Try again.",
    );
  }

  private cameraCard() {
    const read = this.cameras.value;
    if (omitted(read)) return nothing;
    const current = answer(read);
    const id = `${this.uid}-camera`;
    const failed = read?.status === "failed" || this.edits.camera.verify;
    return html`<section class="settings-card settings-page-card printer-settings" aria-labelledby=${id}>
      ${settingsHeading("Cameras view", "Your profile", id)}
      ${
        failed
          ? this.readError("camera", this.cameras, "Could not read the Cameras view settings.")
          : current
            ? html`
        ${this.feedback("camera")}${this.cameraControls(current, id)}
      `
            : html`<p role="status">Loading the Cameras view settings…</p>`
      }
    </section>`;
  }

  private cameraControls(current: CameraPreferences, id: string) {
    const disabled = !!this.edits.camera.pending;
    const edit = (patch: Partial<CameraPreferences>) => this.editCamera(current, patch);
    const modes = settingSelect(
      "Live feeds",
      current.liveFeeds,
      choices(cameraModes),
      (value) => edit({ liveFeeds: value as CameraPreferences["liveFeeds"] }),
      disabled,
      `${id}-help`,
    );
    const rate = settingSelect(
      "Maximum frame rate",
      current.maxFps,
      numberChoices(cameraFrameRates, (fps) => (fps ? `${fps} fps` : "Original")),
      (value) => edit({ maxFps: Number(value) }),
      disabled,
      `${id}-fps`,
    );
    return html`<div class="printer-settings-controls printers-settings-controls">
      ${modes}${rate}
      <p class="hint" id=${`${id}-fps`}>Limits each live feed across all printer views without affecting snapshot refresh
        or other viewers. With a limit, RTSP and WebRTC feeds show only key frames, so the actual frame rate may be lower.</p>
      ${
        current.liveFeeds === "limited"
          ? html`
        ${settingSelect(
          "Maximum live feeds",
          current.maxLiveFeeds,
          numberChoices(cameraFeedLimits, (n) => n),
          (value) => edit({ maxLiveFeeds: Number(value) }),
          disabled,
        )}
        ${settingSelect(
          "Refresh other tiles every",
          current.snapshotIntervalSeconds,
          numberChoices(cameraSnapshotIntervals, (seconds) => `${seconds} seconds`),
          (value) => edit({ snapshotIntervalSeconds: Number(value) }),
          disabled,
        )}
      `
          : nothing
      }
      <div class="camera-view-toggle printers-settings-row">
        <span id=${`${id}-show`}>Show printers without a camera</span>
        <button type="button" class="switch printers-settings-switch" role="switch" aria-checked=${current.showWithoutCamera ? "true" : "false"}
          aria-labelledby=${`${id}-show`} ?disabled=${disabled}
          @click=${() => edit({ showWithoutCamera: !current.showWithoutCamera })}></button>
      </div>
    </div>
    <p class="hint printer-settings-help printers-settings-help" id=${`${id}-help`}>Live feeds: All open tiles, A set number, or Paused until
      played. With a set number, tiles over the limit show a snapshot. Collapsing a tile always stops its feed.</p>`;
  }

  private policyCard() {
    const read = this.policy.value;
    if (omitted(read)) return nothing;
    const current = answer(read);
    const id = `${this.uid}-policy`;
    const failed = read?.status === "failed" || this.edits.policy.verify;
    const busy = failed || !!this.edits.policy.pending;
    const change = (value: string) => {
      if (!current || busy || current.threshold === value) return;
      void this.save(
        "policy",
        savePolicy,
        { ...current, threshold: value as Policy["threshold"] },
        (result) =>
          result.changed
            ? { code: "changed", text: "The recording threshold changed elsewhere. Review it before trying again." }
            : undefined,
        "Could not save the recording threshold. Try again.",
      );
    };
    return html`<section class="settings-card settings-page-card printer-settings" aria-labelledby=${id}>
      ${settingsHeading("Print history", "Workshop", id)}
      <p class="printer-settings-controls printers-settings-controls"><a class="streaming-settings-link printers-settings-link"
        href=${this.href("/timelapses?view=settings")}>Timelapse capture settings</a></p>
      ${
        failed
          ? this.readError(
              "policy",
              this.policy,
              "Could not read the current recording threshold. Try again before making changes.",
            )
          : this.feedback("policy")
      }
      ${
        current
          ? html`
        <div class="printer-settings-controls printers-settings-controls">
          ${settingSelect("Record a print at", current.threshold, choices(thresholds), change, busy, `${id}-help`)}
        </div>
        <p class="hint printer-settings-help printers-settings-help" id=${`${id}-help`}>Applies to new jobs only. First filament flow requires
          measured extrusion from Moonraker, not heating or estimates. For Bambu or PrusaLink printers, choose printer
          acceptance or successful completion.</p>
      `
          : !failed
            ? html`<p role="status">Loading the recording threshold…</p>`
            : nothing
      }
    </section>`;
  }

  private overlayShortcut() {
    const href = this.href("/settings?category=printers&view=overlays");
    return html`<section class="settings-card settings-page-card">
      ${settingsHeading("Streaming overlays", "Workshop", undefined, "Share one printer’s camera and selected details with OBS.")}
      <a class="streaming-settings-link printers-settings-link" href=${href} @click=${(e: MouseEvent) => {
        if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
        e.preventDefault();
        this.settings?.navigate(href);
      }}>Open streaming overlays</a>
    </section>`;
  }

  protected override render() {
    if (!this.settings) return nothing;
    return html`<div class="settings-columns settings-page-columns">
      ${this.fleetCard()}
      ${this.cameraCard()}
      ${this.admin ? this.overlayShortcut() : nothing}
      ${this.admin ? this.policyCard() : nothing}
    </div>`;
  }
}

export { PrintersSettings as element };
