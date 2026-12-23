import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveControllerHost } from "lit";
import type { Library } from "../screen/library";
import { projectSize } from "../screen/project-presentation";
import { webUrl } from "../screen/web-url";
import { type Problem, single3mf } from "./file-problems";
import { type ManualFields, type ManualSource, manualAttempt } from "./import-attempts";
import { InboxPicker } from "./inbox-picker";
import { IntakeTransfer } from "./intake-transfer";
import type { ListingResult } from "./listing";
import { LocationChoice } from "./review-resources";
import { alert, button, field, intakeClass, intakeId } from "./ui";

const blank: ManualFields = { title: "", source_url: "", creator: "", license: "" };

interface RenderOptions {
  readonly runtime: BrowserRuntime;
  readonly library: Library;
  readonly results?: readonly ListingResult[] | undefined;
  readonly saved: (project: string) => void;
  readonly cancel: () => void;
}

export class ManualImport {
  private readonly input = intakeId("manual-file");
  private readonly location: LocationChoice;
  private readonly inbox: InboxPicker;
  private readonly save: IntakeTransfer;
  private draft = blank;
  private source: ManualSource | undefined;
  private profile: { scope: string | undefined } | undefined;
  private rejected: Problem | undefined;
  private problem: Problem | null = null;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    this.location = new LocationChoice(host);
    this.inbox = new InboxPicker(host);
    this.save = new IntakeTransfer(host);
  }

  use(runtime?: BrowserRuntime, library?: Library) {
    this.location.use(runtime);
    this.inbox.use(runtime, library?.inboxes);
    const failure = this.save.error;
    if (!failure || this.rejected === failure || this.save.pinned) return;
    this.rejected = failure;
    if (failure.code === "invalid_file") {
      this.source = undefined;
      this.clearInput();
    }
    if (failure.code === "destination_conflict") this.location.refresh();
  }

  clear() {
    this.draft = blank;
    this.source = undefined;
    this.profile = undefined;
    this.problem = null;
    this.rejected = undefined;
    this.inbox.reset();
    this.location.reset();
    this.save.reset();
    this.clearInput();
  }

  render(options: RenderOptions) {
    const { library } = options;
    const changed = this.changedProfile(library);
    const listing = options.results?.find(({ url }) => url === this.draft.source_url.trim());
    return html`<form class=${`card ${intakeClass("panel")} ${intakeClass("manual")}`} aria-label="Import 3MF"
      @submit=${(event: SubmitEvent) => {
        event.preventDefault();
        this.submit(options, listing);
      }}>
      <p>Choose a completed 3MF and its listing.</p>
      ${this.location.render(Boolean(this.save.pinned), this.save.pinned?.location)}
      <fieldset class=${intakeClass("content")} ?disabled=${Boolean(this.save.pinned) || changed}>
        ${this.file(library)}
        ${this.attribution(listing)}
      </fieldset>
      ${this.feedback(changed)}
      ${this.actions(options, changed)}
    </form>`;
  }

  private changedProfile(library: Library) {
    return Boolean(this.profile && this.profile.scope !== library.importScope);
  }

  private feedback(changed: boolean) {
    const problem = this.save.error;
    return html`${changed ? alert("profile_changed", "Your profile changed. Return to Library and start a new import.") : nothing}
      ${this.save.pending ? html`<p role="status">Saving project…</p>` : nothing}
      ${problem ? alert(problem.code, problem.message) : nothing}`;
  }

  private actions({ library, runtime, saved, cancel }: RenderOptions, changed: boolean) {
    const retry = this.save.retryLabel;
    const ready = Boolean(this.source && this.location.destination && webUrl(this.draft.source_url.trim()));
    return html`<div class=${intakeClass("actions")}>
      ${button("Cancel", cancel, { secondary: true, disabled: this.save.pending })}
      ${
        retry
          ? button(retry, () => this.save.retry(runtime, library.importScope, saved), { disabled: changed })
          : button("Save project", undefined, {
              type: "submit",
              disabled: !ready || changed || Boolean(this.save.pinned),
            })
      }
    </div>`;
  }

  private submit({ runtime, library, saved }: RenderOptions, listing?: ListingResult) {
    const fields = this.fields();
    const { source } = this;
    const location = this.location.destination;
    if (!source || !location || !webUrl(fields.source_url) || this.changedProfile(library)) return;
    this.save.start(runtime, () => manualAttempt(source, fields, location, library.importScope ?? "", listing), saved);
  }

  private file(library: Library) {
    const source = this.source;
    return html`<label class=${intakeClass("form-field")}>3MF file
      <input id=${this.input} class=${intakeClass("form-input")} type="file" accept=".3mf" aria-label="3MF file"
        ?required=${!source} aria-invalid=${this.problem ? "true" : nothing}
        @change=${(event: Event) => this.choose(event, library.importScope)} />
      </label>
      ${this.problem ? alert(this.problem.code, this.problem.message) : nothing}
      ${this.inbox.render(
        library.inboxes ?? [],
        (next) => {
          this.clearInput();
          this.problem = null;
          this.source = next;
          this.profile = { scope: library.importScope };
          this.save.reset();
        },
        false,
      )}
      ${
        source?.kind === "inbox"
          ? html`<p role="status">Selected from ${source.inbox}:
        <strong>${source.file.name}</strong> · ${projectSize(source.file.size)}</p>`
          : nothing
      }`;
  }

  private choose(event: Event, scope?: string) {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) return;
    const files = input.files;
    this.problem = files?.length ? single3mf(files) : null;
    if (this.problem) input.value = "";
    const file = input.files?.[0];
    this.source = file && !this.problem ? { kind: "local", file } : undefined;
    this.profile = this.source ? { scope } : undefined;
    this.save.reset();
  }

  private clearInput() {
    const input = this.host.querySelector<HTMLInputElement>(`#${this.input}`);
    if (input) input.value = "";
  }

  private fields(): ManualFields {
    const { title, creator, source_url, license } = this.draft;
    return { title: title.trim(), creator: creator.trim(), source_url: source_url.trim(), license: license.trim() };
  }

  private update(name: keyof ManualFields) {
    return (value: string) => {
      this.draft = { ...this.draft, [name]: value };
      this.save.reset();
    };
  }

  private attribution(listing?: ListingResult) {
    return html`${field("Project name", this.draft.title, this.update("title"), {
      placeholder: this.source?.file.name.replace(/\.3mf$/i, "").trim(),
      hint: "Optional. Leave blank to use the 3MF title, the matching Discover title, or the filename.",
    })}
    ${field("Original listing URL", this.draft.source_url, this.update("source_url"), {
      hint: "Use an http:// or https:// address. This is for attribution only.",
      type: "url",
      required: true,
    })}
    ${listing ? html`<p>Using the matching Discover result for fallback details.</p>` : nothing}
    <div class=${intakeClass("optional")}>
      ${field("Creator (optional)", this.draft.creator, this.update("creator"))}
      ${field("License (optional)", this.draft.license, this.update("license"))}
    </div>`;
  }
}
