import { type BrowserRuntime, type ReadValue, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, noChange, nothing, type ReactiveController } from "lit";
import { ProjectsDialog } from "../dialog";
import { banner, button, cardHelp, scopeBadge } from "../ui";
import { accessDenied, type StorageLocation, type StorageSettings, storageSettings } from "./data";
import { StorageEditor } from "./editor";
import { storageDialogBody, storageDialogHeading } from "./manage";

let nextHeading = 0;

export class StoragePanel implements ReactiveController {
  private readonly resource: ResourceController<StorageSettings>;
  private readonly editor: StorageEditor;
  private readonly dialog: ProjectsDialog;
  private readonly heading = `project-storage-heading-${++nextHeading}`;
  private runtime: BrowserRuntime | undefined;
  private watched: BrowserRuntime | undefined;
  private visible = true;
  private keepHidden = false;

  constructor(private readonly host: LitElement) {
    this.resource = new ResourceController(host);
    this.editor = new StorageEditor(host);
    this.dialog = new ProjectsDialog(host);
    host.addController(this);
  }

  use(runtime: BrowserRuntime | undefined, visible = true) {
    if (this.runtime !== runtime) this.watch(undefined);
    this.runtime = runtime;
    this.visible = visible;
    this.bindEditor(runtime);
    if (visible) this.watch(runtime);
  }

  private watch(runtime: BrowserRuntime | undefined) {
    if (this.watched === runtime) return;
    this.watched = runtime;
    this.resource.use(runtime, runtime ? storageSettings : undefined);
  }

  get locations(): StorageLocation[] | undefined {
    if (this.editor.denied || !this.runtime?.apiBase("projects") || !this.runtime.session) return [];
    const value = this.resource.value;
    if (!value || value.status === "loading") return undefined;
    return value.status === "ready" ? value.data.locations : [];
  }

  get unavailable() {
    const value = this.resource.value;
    return this.editor.denied || (value?.status === "failed" && !value.data);
  }

  hostUpdate() {
    this.bindEditor(this.runtime);
    if (deniedRead(this.resource.value)) this.editor.reset();
  }

  hostUpdated() {
    const draft = this.editor.draft;
    if (draft) {
      this.dialog.sync(this.visible, { heading: storageDialogHeading(draft) });
    } else {
      this.dialog.sync(this.visible);
    }
    if (this.editor.takeRemovalFocus() && this.visible) {
      // Lit can reuse a removed row's button for the next location rather than detach it.
      this.headingElement()?.focus();
    }
  }

  hostDisconnected() {
    this.editor.reset();
    this.keepHidden = false;
  }

  render(ingressPath: string) {
    if (this.runtime && !this.visible) return this.keepHidden ? noChange : nothing;
    this.keepHidden = !!this.runtime;
    const value = this.resource.value;
    const data = displayData(value, this.editor.denied);
    return html`
      <section class="settings-page-card projects-settings-storage" aria-labelledby=${this.heading} id="storage-locations" tabindex="-1">
        <header>
          <div class="settings-page-heading-row">
            <h3 class="projects-settings-storage-heading" id=${this.heading} tabindex="-1">Storage locations</h3>
            ${scopeBadge("Workshop")}
          </div>
          ${
            data
              ? html`<p class="projects-settings-storage-intro">Choose the default for new projects. A different default won’t move existing files.</p>`
              : nothing
          }
          ${cardHelp("storage-locations")}
          <a class="link-chip" href=${`${ingressPath}/settings?category=storage`}>Manage quotas and storage policies</a>
        </header>
        ${this.readStatus(value, data)}
        ${data ? this.renderAnswer(data) : nothing}
      </section>
    `;
  }

  private bindEditor(runtime: BrowserRuntime | undefined) {
    if (this.editor.use(runtime)) this.keepHidden = false;
  }

  private readStatus(value: ReadValue<StorageSettings> | undefined, data: StorageSettings | undefined) {
    if (this.editor.denied) {
      return html`${banner("storage_access_denied", "Storage settings are unavailable.")}
        ${button("Retry storage settings", this.editor.retryAccess, { variant: "secondary", disabled: this.editor.busy })}`;
    }
    if (value?.status === "failed") {
      return html`${banner(
        "storage_load_failed",
        data
          ? "Could not refresh storage settings. The displayed settings may be out of date."
          : "Could not load storage settings.",
      )}${button("Retry storage settings", () => this.resource.retry(), { variant: "secondary" })}`;
    }
    if (value?.status === "not-installed") {
      return html`<p role="status" aria-label="Not installed">Projects is not installed.</p>`;
    }
    if (value?.status === "signed-out" || !this.runtime) {
      return html`<p role="status" aria-label="No access">Sign in as an Admin to manage storage settings.</p>`;
    }
    if (!value || value.status === "loading") {
      return html`<p role="status" aria-label="Loading storage settings">Loading storage settings…</p>`;
    }
    return nothing;
  }

  private renderAnswer(settings: StorageSettings) {
    const { editor, dialog } = this;
    const open = (event: MouseEvent, location?: StorageLocation) => {
      dialog.remember(event.currentTarget);
      editor.open(settings, location);
    };
    const canAdd = settings.can_add_s3 || settings.roots.length > 0;
    return html`
      <div>${settings.locations.map((location) => locationRow(location, settings, editor, open))}</div>
      ${canAdd ? html`<div>${button("Add location", open, { disabled: editor.disabled })}</div>` : nothing}
      ${storageHint(settings.locations.length > 0, canAdd)}
      ${editor.draft ? this.renderDialog(editor.draft) : editor.renderFeedback()}
    `;
  }

  private renderDialog(draft: NonNullable<StorageEditor["draft"]>) {
    return this.dialog.render({
      heading: storageDialogHeading(draft),
      busy: this.editor.busy,
      cancel: this.editor.cancel,
      className: "projects-settings-storage-dialog",
      body: html`${storageDialogBody(draft, this.editor)}${this.editor.renderFeedback()}`,
      fallbackFocus: () => this.headingElement(),
    });
  }

  private headingElement() {
    return this.host.querySelector<HTMLElement>(`#${this.heading}`);
  }
}

function deniedRead(value: ReadValue<StorageSettings> | undefined) {
  return value?.status === "failed" && accessDenied(value.error);
}

function displayData(value: ReadValue<StorageSettings> | undefined, denied: boolean) {
  if (denied || deniedRead(value)) return undefined;
  return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
}

function storageHint(hasLocations: boolean, canAdd: boolean) {
  return html`<p class="hint projects-settings-storage-hint">
    ${
      hasLocations
        ? "A location in use cannot be removed or pointed at a different destination."
        : "No storage locations are configured."
    }
    ${
      canAdd
        ? nothing
        : "No new server folders or S3 connections are available. Contact the workshop operator to add one."
    }
  </p>`;
}

function locationRow(
  location: StorageLocation,
  settings: StorageSettings,
  editor: StorageEditor,
  open: (event: MouseEvent, location: StorageLocation) => void,
) {
  const manage = (event: MouseEvent) => open(event, location);
  return html`
    <fieldset aria-label=${location.name} class="projects-settings-storage-row" ?disabled=${editor.disabled}>
      <div>
        <strong class="projects-settings-storage-name">${location.name}</strong>
        <p class="quiet">${description(location)}</p>
      </div>
      <span>${location.available ? "Connected" : "Unavailable"}</span>
      <div>${defaultAction(location, settings, editor, manage)}</div>
      <div class="projects-settings-storage-manage">${button("Manage", manage, { variant: "secondary", disabled: editor.disabled })}</div>
    </fieldset>
  `;
}

function defaultAction(
  location: StorageLocation,
  settings: StorageSettings,
  editor: StorageEditor,
  manage: (event: MouseEvent) => void,
) {
  if (location.is_default) return html`<span class="quiet">Default</span>`;
  const options = { variant: "link" as const, disabled: editor.disabled };
  if (location.available) {
    return button(
      "Make default",
      () => editor.submit({ action: "make_default", id: location.id }, settings.revision),
      options,
    );
  }
  return location.kind === "external" && settings.can_add_s3 ? button("Test connection", manage, options) : nothing;
}

function description({ kind, root }: StorageLocation) {
  switch (kind) {
    case "bundled":
      return "RustFS · Bundled";
    case "managed":
      return "S3-compatible · Deployment managed";
    case "filesystem":
      return root ? `Filesystem · ${root}` : "Filesystem";
    case "external":
      return "S3-compatible · Private bucket";
    default:
      return kind satisfies never;
  }
}
