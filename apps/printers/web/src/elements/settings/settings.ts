import { type ReadValue, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import {
  type CameraPreferences,
  cameraPreferences,
  type FleetLayout,
  type FleetPreference,
  fleetPreference,
  type Policy,
  recordingPolicy,
  SettingUnavailable,
  saveCamera,
  saveFleet,
  savePolicy,
} from "../../settings/preferences";
import { answer, available, SettingsElement, SettingsModal } from "../../settings/view";
import { cameraControls, card, fleetControls, fleetDialog, overlayShortcut, policyControls } from "./cards";
import { PreferenceEdits, profileChanged, signedOut } from "./edits";
import { syncSelects } from "./select";
import "./settings.css";

function omitted<T>(value: ReadValue<T | null> | undefined) {
  return !available(value) || (value?.status === "failed" && value.error instanceof SettingUnavailable);
}

class PrintersSettings extends SettingsElement {
  private readonly fleet = new ResourceController<FleetPreference | null>(this);
  private readonly cameras = new ResourceController<CameraPreferences | null>(this);
  private readonly policy = new ResourceController<Policy | null>(this);
  private readonly modal = new SettingsModal(this);
  private opener: FleetPreference | undefined;
  private readonly edits = new PreferenceEdits({
    runtime: () => this.runtime,
    refresh: () => this.requestUpdate(),
    connected: () => this.isConnected,
    signIn: () => this.signIn(),
    closeFleet: () => {
      this.opener = undefined;
    },
  });
  private reported: boolean | undefined;
  private reportedBy: SectionContext["reportAvailable"] | undefined;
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
    this.edits.reset();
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
    this.checkPolicyAccess();
    this.reportAvailability(this.settings.reportAvailable);
    syncSelects(this);
  }

  private checkPolicyAccess() {
    const read = this.policy.value;
    if (read?.status === "failed" && signedOut(read.error) && !this.authReported) {
      this.authReported = true;
      this.signIn();
    }
  }

  private reportAvailability(report: SectionContext["reportAvailable"]) {
    const reachable =
      !omitted(this.fleet.value) || !omitted(this.cameras.value) || (this.admin && !omitted(this.policy.value));
    if (this.reported === reachable && this.reportedBy === report) return;
    this.reported = reachable;
    this.reportedBy = report;
    report(reachable);
  }

  private chooseFleet(layout: FleetLayout) {
    const current = this.opener;
    if (!current) return;
    void this.edits.save(
      "fleet",
      saveFleet,
      { current, layout },
      (result) => {
        this.opener = undefined;
        return result.outcome === "profile-changed" ? profileChanged("default view") : undefined;
      },
      "Could not save the default view. Try again.",
    );
  }

  private fleetCard() {
    const read = this.fleet.value;
    if (omitted(read)) return nothing;
    const id = `${this.uid}-fleet`;
    const current = answer(read);
    const failed = read?.status === "failed" || this.edits.state("fleet").verify;
    return card(
      "Fleet display",
      "Your profile",
      id,
      failed
        ? this.edits.readError("fleet", this.fleet, "Could not read the default view.")
        : current
          ? this.fleetView(id, current)
          : html`<p role="status">Loading the default view…</p>`,
      "fleet-display-settings",
    );
  }

  private fleetView(id: string, current: FleetPreference) {
    const pending = !!this.edits.state("fleet").pending;
    const feedback = this.edits.feedback("fleet");
    return html`${fleetControls(id, current, pending, (event) => {
      this.modal.remember(event.currentTarget);
      this.opener = current;
      this.edits.clear("fleet");
    })}${
      this.opener
        ? fleetDialog(
            `${this.uid}-default`,
            pending,
            feedback,
            (layout) => this.chooseFleet(layout),
            () => {
              if (this.edits.state("fleet").pending) return;
              this.opener = undefined;
              this.edits.clear("fleet");
            },
          )
        : feedback
    }`;
  }

  private editCamera(current: CameraPreferences, patch: Partial<CameraPreferences>) {
    void this.edits.save(
      "camera",
      saveCamera,
      { current, patch },
      (result) => (result.outcome === "profile-changed" ? profileChanged("Cameras view settings") : undefined),
      "Could not save the Cameras view settings. Try again.",
    );
  }

  private cameraCard() {
    const read = this.cameras.value;
    if (omitted(read)) return nothing;
    const current = answer(read);
    const id = `${this.uid}-camera`;
    const failed = read?.status === "failed" || this.edits.state("camera").verify;
    return card(
      "Cameras view",
      "Your profile",
      id,
      failed
        ? this.edits.readError("camera", this.cameras, "Could not read the Cameras view settings.")
        : current
          ? html`${this.edits.feedback("camera")}${cameraControls(
              current,
              id,
              !!this.edits.state("camera").pending,
              (patch) => this.editCamera(current, patch),
            )}`
          : html`<p role="status">Loading the Cameras view settings…</p>`,
    );
  }

  private editPolicy(current: Policy, threshold: Policy["threshold"]) {
    if (current.threshold === threshold) return;
    void this.edits.save(
      "policy",
      savePolicy,
      { ...current, threshold },
      (result) =>
        result.changed
          ? { code: "changed", text: "The recording threshold changed elsewhere. Review it before trying again." }
          : undefined,
      "Could not save the recording threshold. Try again.",
    );
  }

  private policyCard() {
    const read = this.policy.value;
    if (omitted(read)) return nothing;
    const current = answer(read);
    const id = `${this.uid}-policy`;
    const failed = read?.status === "failed" || this.edits.state("policy").verify;
    const busy = failed || !!this.edits.state("policy").pending;
    return card(
      "Print history",
      "Workshop",
      id,
      html`
      <p class="printer-settings-controls printers-settings-controls"><a class="streaming-settings-link printers-settings-link"
        href=${this.href("/timelapses?view=settings")}>Timelapse capture settings</a></p>
      ${
        failed
          ? this.edits.readError(
              "policy",
              this.policy,
              "Could not read the current recording threshold. Try again before making changes.",
            )
          : this.edits.feedback("policy")
      }
      ${
        current
          ? policyControls(id, current, busy, (value) => {
              if (!busy) this.editPolicy(current, value as Policy["threshold"]);
            })
          : !failed
            ? html`<p role="status">Loading the recording threshold…</p>`
            : nothing
      }`,
    );
  }

  protected override render() {
    if (!this.settings) return nothing;
    const overlays = this.href("/settings?category=printers&view=overlays");
    return html`<div class="settings-columns settings-page-columns">
      ${this.fleetCard()}
      ${this.cameraCard()}
      ${this.admin ? overlayShortcut(overlays, this.settings.navigate) : nothing}
      ${this.admin ? this.policyCard() : nothing}
    </div>`;
  }
}

export { PrintersSettings as element };
