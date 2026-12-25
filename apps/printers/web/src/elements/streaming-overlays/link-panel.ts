import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveController, type TemplateResult } from "lit";
import {
  createLink,
  type LinkRequest,
  OverlayError,
  type OverlayPrinter,
  type OverlayToken,
  overlayTokens,
  revokeToken,
} from "../../settings/overlay-api";
import { fieldLabels, type OverlayOptions, overlayUrl } from "../../settings/overlay-options";
import { type SettingsElement, SettingsModal } from "../../settings/view";
import {
  browserSource,
  type CreationStatus,
  creationForm,
  type IssuedLink,
  type LinkDraft,
  lifetimeLabels,
  linkDialog,
  outputDialog,
  type RevocationStatus,
  revocationForm,
  tokenList,
  tokenPrinter,
} from "./link-views";

type Creation = { kind: "create"; draft: LinkDraft; details: string[]; status: CreationStatus };
type Revocation = { kind: "revoke"; token: OverlayToken; status: RevocationStatus };
type Dialog = { kind: "output" } | Creation | Revocation;

type LinkContext = {
  uid: string;
  runtime(): BrowserRuntime;
  checkAuth(error: unknown): void;
  refreshFleet(): void;
};

function linkRequest({ draft, details, status }: Creation): LinkRequest | undefined {
  if (status === "pending" || status === "conflict" || !details.length) return;
  const { printer, options, hours } = draft;
  const label = draft.label.trim();
  if (!printer.overlay_revision || !label) return;
  return {
    printer_id: printer.id,
    revision: printer.overlay_revision,
    label,
    video: options.video,
    fields: options.fields,
    lifetime_hours: hours,
  };
}

/** Owns link mutations and their confirmation state; a dismissed dialog cannot publish a late result. */
export class LinkPanel implements ReactiveController {
  private readonly tokens: ResourceController<OverlayToken[]>;
  private readonly modal: SettingsModal;
  private dialog: Dialog | undefined;
  private issued: IssuedLink | undefined;
  private notice = "";
  private focusIssued = false;
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor(
    private readonly element: SettingsElement,
    private readonly context: LinkContext,
  ) {
    this.tokens = new ResourceController(element);
    this.modal = new SettingsModal(element);
    element.addController(this);
  }

  watch(active: boolean) {
    if (active === (this.timer !== undefined)) return;
    this.tokens.use(active ? this.context.runtime() : undefined, active ? overlayTokens : undefined);
    clearInterval(this.timer);
    this.timer = active ? setInterval(() => this.element.requestUpdate(), 30000) : undefined;
  }

  hostDisconnected() {
    this.watch(false);
  }

  hostUpdated() {
    const read = this.tokens.value;
    if (read?.status === "failed") this.context.checkAuth(read.error);
    if (this.focusIssued) {
      this.focusIssued = false;
      this.element.querySelector<HTMLElement>("[data-issued-heading]")?.focus();
    }
  }

  reset() {
    this.dialog = this.issued = undefined;
    this.focusIssued = false;
    this.notice = "";
  }

  clearIssued() {
    this.issued = undefined;
  }

  openOutput(opener: EventTarget | null) {
    this.open({ kind: "output" }, opener);
  }

  openCreation(opener: EventTarget | null, printer: OverlayPrinter, options: OverlayOptions) {
    const details: string[] = options.fields.map((field) => fieldLabels[field]);
    if (options.video) details.unshift("Camera video");
    this.open({ kind: "create", draft: { printer, options, label: "", hours: 24 }, details, status: "ready" }, opener);
  }

  output(frame: TemplateResult) {
    return this.dialog?.kind === "output" ? outputDialog(this.context.uid, frame, this.close) : frame;
  }

  builderLinks() {
    const creation = this.dialog?.kind === "create" ? this.creationDialog(this.dialog) : nothing;
    const issued = this.issued;
    const source = issued
      ? browserSource(issued, this.notice, () => void this.copy(issued), this.dismissIssued)
      : nothing;
    return html`${creation}${source}`;
  }

  private creationDialog(dialog: Creation) {
    const form = creationForm({
      draft: dialog.draft,
      details: dialog.details,
      status: dialog.status,
      disabled: !linkRequest(dialog),
      change: () => this.element.requestUpdate(),
      cancel: this.close,
      submit: () => void this.issue(dialog),
    });
    return linkDialog(this.context.uid, "Create OBS link", "overlay-create", form, this.close);
  }

  tokenPanel(printers: readonly OverlayPrinter[]) {
    const dialog = this.dialog?.kind === "revoke" ? this.revocationDialog(this.dialog, printers) : nothing;
    return html`<section id="overlay-tokens" tabindex="-1" aria-label="Overlay tokens" class="settings-card settings-page-card overlay-tokens printers-streaming-overlays-tokens">
      ${tokenList(
        printers,
        this.tokens.value,
        () => this.tokens.retry(),
        (token, opener) => this.open({ kind: "revoke", token, status: "ready" }, opener),
      )}
      ${dialog}
    </section>`;
  }

  private revocationDialog(dialog: Revocation, printers: readonly OverlayPrinter[]) {
    const description = `${this.context.uid}-revoke-scope`;
    const form = revocationForm(
      dialog.token,
      tokenPrinter(dialog.token, printers),
      dialog.status,
      this.close,
      () => void this.revoke(dialog),
      description,
    );
    return linkDialog(this.context.uid, "Revoke overlay token?", "overlay-revoke", form, this.close, description);
  }
  private open(dialog: Dialog, opener: EventTarget | null) {
    this.modal.remember(opener);
    this.dialog = dialog;
    this.element.requestUpdate();
  }

  private readonly close = () => {
    if (this.dialog?.kind !== "output" && this.dialog?.status === "pending") return;
    this.dialog = undefined;
    this.element.requestUpdate();
  };

  private readonly dismissIssued = () => {
    this.clearIssued();
    this.element.requestUpdate();
  };

  private async issue(creation: Creation) {
    const request = linkRequest(creation);
    if (!request) return;
    creation.status = "pending";
    this.element.requestUpdate();
    try {
      let token: string | undefined;
      const mutation = createLink((value) => {
        token = value;
      });
      await this.context.runtime().mutate(mutation, request);
      if (this.dialog !== creation || !token || !this.element.settings) return;
      const { draft, details } = creation;
      this.issued = {
        url: overlayUrl(this.element.settings.returnUrl, draft.options, token),
        description: `${draft.printer.name} · ${request.label} · Expires in ${lifetimeLabels[request.lifetime_hours]} · ${details.join(" · ")}`,
      };
      this.notice = "";
      this.focusIssued = true;
      creation.status = "ready";
      this.close();
    } catch (error) {
      this.creationFailed(creation, error);
    }
  }

  private creationFailed(creation: Creation, error: unknown) {
    if (this.dialog !== creation) return;
    this.context.checkAuth(error);
    creation.status = error instanceof OverlayError && error.status === 409 ? "conflict" : "failed";
    if (creation.status === "conflict") this.context.refreshFleet();
    this.element.requestUpdate();
  }

  private async revoke(revocation: Revocation) {
    if (revocation.status === "pending") return;
    revocation.status = "pending";
    this.element.requestUpdate();
    try {
      await this.context.runtime().mutate(revokeToken, revocation.token.id);
      if (this.dialog !== revocation) return;
      revocation.status = "ready";
      this.close();
    } catch (error) {
      if (this.dialog !== revocation) return;
      this.context.checkAuth(error);
      revocation.status = "failed";
      this.element.requestUpdate();
    }
  }

  private async copy(issued: IssuedLink) {
    const input = this.element.querySelector<HTMLInputElement>("[data-obs-url]");
    if (!input) return;
    try {
      const clipboard = this.element.ownerDocument.defaultView?.navigator.clipboard;
      if (!clipboard) throw new Error("Clipboard unavailable");
      await clipboard.writeText(input.value);
      if (this.issued !== issued || !input.isConnected) return;
      this.notice = "URL copied.";
    } catch {
      if (this.issued !== issued || !input.isConnected) return;
      input.focus();
      input.select();
      this.notice = "Could not copy automatically. Copy the selected URL instead.";
    }
    this.element.requestUpdate();
  }
}
