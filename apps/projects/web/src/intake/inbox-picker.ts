import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveControllerHost } from "lit";
import { projectSize } from "../screen/project-presentation";
import { type InboxFile, type InboxSource, inboxResource } from "./intake-api";
import { alert, button, intakeClass, intakeId, select } from "./ui";

const modified = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

export class InboxPicker {
  private readonly resource: ResourceController<{ files: InboxFile[]; truncated: boolean }>;
  private readonly id = intakeId("inbox");
  private runtime: BrowserRuntime | undefined;
  private current: string | undefined;
  private observedVisit = 0;
  private named: string | undefined;
  private visit = 0;
  open = false;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    this.resource = new ResourceController(host);
  }

  use(runtime: BrowserRuntime | undefined, names: readonly string[] = []) {
    const name = this.open && runtime ? this.availableInbox(names) : undefined;
    if (this.runtime === runtime && this.current === name && this.observedVisit === this.visit) return;
    this.runtime = runtime;
    this.current = name;
    this.observedVisit = this.visit;
    this.bind(runtime, name);
  }

  private availableInbox(names: readonly string[]) {
    return this.named && names.includes(this.named) ? this.named : names[0];
  }

  private bind(runtime?: BrowserRuntime, name?: string) {
    if (!name) {
      this.resource.use(undefined, undefined);
      return;
    }
    const definition = inboxResource(name);
    this.resource.use(runtime, { ...definition, key: [...definition.key, this.id, this.visit] });
  }

  reset() {
    this.open = false;
    this.named = undefined;
    ++this.visit;
  }

  render(names: readonly string[], selectSource: (source: InboxSource) => void, disabled: boolean, local?: unknown) {
    const [first] = names;
    if (!first) return local ?? nothing;
    const inbox = this.current ?? first;
    return html`${this.open ? nothing : local}
      <div class=${intakeClass("inbox")}>
        <button type="button" id=${this.id} class=${intakeClass("secondary")} aria-expanded=${this.open ? "true" : "false"}
          ?disabled=${disabled} @click=${this.toggle}>${this.open ? (local ? "Use a local file" : "Close Inbox") : "Choose from Inbox"}</button>
        ${this.open ? this.contents(names, inbox, selectSource, disabled) : nothing}
      </div>`;
  }

  private toggle = () => {
    this.open = !this.open;
    ++this.visit;
    this.host.requestUpdate();
  };

  private choose = (name: string) => {
    this.named = name;
    ++this.visit;
    this.host.requestUpdate();
  };

  private contents(names: readonly string[], inbox: string, choose: (source: InboxSource) => void, disabled: boolean) {
    return html`<p>Projects copies the 3MF into your Library and leaves the original untouched.</p>
      ${
        names.length === 1
          ? html`<p>Inbox folder <strong>${inbox}</strong></p>`
          : select(
              "Inbox folder",
              inbox,
              this.choose,
              names.map((name) => ({ id: name, label: name })),
              disabled,
            )
      }
      ${button("Refresh Inbox", () => this.choose(inbox), { secondary: true, disabled: disabled || this.resource.value?.status === "loading" })}
      ${this.results((file) => {
        this.toggle();
        this.host.querySelector<HTMLElement>(`#${this.id}`)?.focus({ preventScroll: true });
        choose({ kind: "inbox", inbox, file });
      }, disabled)}`;
  }

  private results(choose: (file: InboxFile) => void, disabled: boolean) {
    const read = this.resource.value;
    if (!read || read.status === "loading") return html`<p role="status">Loading Inbox…</p>`;
    if (read.status !== "ready")
      return alert("inbox_unavailable", "This Inbox is unavailable. Refresh or choose a local file.");
    const { files, truncated } = read.data;
    const notice = truncated
      ? "Partial list. Move older files out of this Inbox and refresh."
      : !files.length
        ? "No 3MF files in this Inbox."
        : null;
    return html`${notice ? html`<p role="status">${notice}</p>` : nothing}
      ${
        files.length
          ? html`<ul class=${intakeClass("inbox-files")}>
        ${files.map(
          (file) => html`<li>${button(`Select ${file.name}`, () => choose(file), { disabled })}
          <small>${projectSize(file.size)} · ${modified.format(file.modified_at * 1000)}</small></li>`,
        )}
      </ul>`
          : nothing
      }`;
  }
}
