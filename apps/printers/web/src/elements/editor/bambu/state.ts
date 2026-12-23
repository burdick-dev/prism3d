import type { BambuControls, DeveloperMode, Printer } from "../../../fleet-data/printers";
import type { EditorHost } from "../local";
import { checkBambu, type PrinterDraft, printerDraft } from "../local-api";
import { signInAgain } from "../requests";
import type { Problem } from "../view";

type Step =
  | { kind: "fields" }
  | { kind: "checking"; request: AbortController }
  | { kind: "result"; mode: DeveloperMode; draft: PrinterDraft };

type ControlsDraft = {
  fallback: "saved" | "changed" | "refused";
  fleetMode: DeveloperMode | undefined;
  fleetVersion: number;
  mode?: DeveloperMode | undefined;
  choice?: BambuControls | undefined;
};

const choiceAfterCheck = {
  on: { unstaged: undefined, monitoring_only: "monitoring_only", manual: undefined, verified: "verified" },
  off: {
    unstaged: "monitoring_only",
    monitoring_only: "monitoring_only",
    manual: "monitoring_only",
    verified: "monitoring_only",
  },
  unverified: {
    unstaged: undefined,
    monitoring_only: "monitoring_only",
    manual: "manual",
    verified: "monitoring_only",
  },
} satisfies Record<DeveloperMode, Record<BambuControls | "unstaged", BambuControls | undefined>>;

export class BambuSetup {
  private current: Step = { kind: "fields" };
  private controls: ControlsDraft;
  private saved: Printer | undefined;
  private confirmation: "unchecked" | "checked" | undefined;
  notice: Problem | undefined;

  constructor(
    private readonly host: EditorHost,
    private readonly initial?: Printer,
  ) {
    this.saved = initial;
    this.controls = { fallback: "saved", fleetMode: initial?.developer_mode, fleetVersion: 0 };
  }

  get observed() {
    return this.controls.mode ?? (this.controls.fallback === "saved" ? this.saved?.developer_mode : undefined);
  }

  get status() {
    return this.controls.choice ?? (this.controls.fallback === "saved" ? this.saved?.bambu_controls : undefined);
  }

  get staged() {
    return this.controls.choice !== undefined;
  }

  get manual() {
    return this.observed === "unverified" ? this.confirmation : undefined;
  }

  get step(): Step {
    const step = this.current;
    if (!this.initial || step.kind !== "result") return step;
    return this.observed ? { ...step, mode: this.observed } : { kind: "fields" };
  }

  fleet(latest: Printer) {
    this.saved = latest.connection_revision === this.initial?.connection_revision ? latest : undefined;
    const mode = this.saved?.developer_mode;
    const controls = this.controls;
    if (mode === controls.fleetMode) return;
    controls.fleetMode = mode;
    // Polling unchanged readings must not supersede an explicit check.
    if (mode !== "on" && mode !== "off") return;
    controls.fleetVersion += 1;
    if (controls.fallback !== "saved") return;
    controls.mode = undefined;
    controls.choice = controls.choice && choiceAfterCheck[mode][controls.choice];
    this.confirmation = undefined;
  }

  dismiss = () => {
    if (this.current.kind === "checking") this.current.request.abort();
    this.current = { kind: "fields" };
    this.confirmation = this.notice = undefined;
    this.host.update();
  };

  confirm(confirmation: typeof this.confirmation) {
    this.confirmation = this.observed === "unverified" ? confirmation : undefined;
    this.host.update();
  }

  choose(controls: BambuControls) {
    if (controls === "manual" && this.manual !== "checked") return;
    this.controls.choice = controls;
    this.dismiss();
  }

  refused() {
    const { controls } = this;
    controls.fallback = "refused";
    if (controls.mode !== "off") controls.mode = undefined;
    if (controls.choice !== "monitoring_only") controls.choice = undefined;
    this.confirmation = undefined;
  }

  change(form: HTMLFormElement, input: HTMLInputElement) {
    if (!this.initial || !["address", "serial", "token"].includes(input.name)) return;
    const controls = this.controls;
    if (controls.fallback !== "refused") controls.fallback = this.binding(printerDraft(form));
    controls.mode = controls.choice = undefined;
    this.dismiss();
  }

  async check(draft: PrinterDraft) {
    if (this.current.kind === "checking") return;
    const request = new AbortController();
    this.current = { kind: "checking", request };
    this.notice = undefined;
    const { runtime, document, update } = this.host;
    update();
    const version = this.controls.fleetVersion;
    const result = await checkBambu(runtime, request.signal, this.scoped(draft), this.initial?.id);
    if (request.signal.aborted) return;
    if ("problem" in result) {
      this.current = { kind: "fields" };
      this.notice = result.problem;
      if (result.problem.code === "signedOut") signInAgain(runtime, document);
      if (this.initial) this.refused();
    } else {
      this.current = { kind: "result", mode: result.mode, draft };
      if (this.initial) this.checked(draft, result.mode, version);
      else this.controls.mode = result.mode;
    }
    update();
  }

  private checked(draft: PrinterDraft, mode: DeveloperMode, version: number) {
    const { controls } = this;
    controls.fallback = this.binding(draft);
    // Do not let an in-flight same-binding recheck overwrite a newer definite fleet report.
    if (controls.fallback === "saved" && controls.fleetVersion !== version) {
      controls.mode = undefined;
      return;
    }
    controls.mode = mode;
    controls.choice = choiceAfterCheck[mode][controls.choice ?? "unstaged"];
  }

  editDraft(form: HTMLFormElement) {
    const draft = this.scoped(printerDraft(form));
    const selected = this.controls.choice ?? (this.binding(draft) === "changed" ? "monitoring_only" : undefined);
    if (selected) draft.bambu_controls = selected;
    return draft;
  }

  private scoped(draft: PrinterDraft): PrinterDraft {
    const revision = this.initial?.connection_revision;
    return revision ? { ...draft, connection_revision: revision } : draft;
  }

  private binding(draft: PrinterDraft) {
    const saved = this.initial;
    const value = (key: string) => String(draft[key] ?? "").trim();
    if (saved && (value("address") !== saved.address || value("serial") !== (saved.serial ?? "") || value("token")))
      return "changed";
    return "saved";
  }
}
