import { html, LitElement, nothing } from "lit";
import { orientCamera } from "../../overlay/camera-browser";
import { graphics } from "../../overlay/graphics";
import { defaultOverlay } from "../../settings/overlay-options";
import { playOverlay } from "./media";
import { parseOverlay } from "./options";
import { followOverlay, type Shared, type SharedCamera } from "./read";
import "./overlay.css";

/** OBS owns this document. Read presentation from the query and the grant only from the fragment. */
class PrintersOverlay extends LitElement {
  private token = "";
  private options = defaultOverlay;
  private shared: Shared | null = null;
  private stopRead: (() => void) | undefined;
  private media:
    | { readonly host: HTMLElement; readonly kind: SharedCamera["kind"]; readonly fallback: boolean; stop(): void }
    | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener("hashchange", this.readLocation);
    this.readLocation();
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener("hashchange", this.readLocation);
    this.reset();
    super.disconnectedCallback();
  }

  private readonly readLocation = () => {
    const location = this.ownerDocument.location;
    const token = location?.hash.slice(1) ?? "";
    if (token === this.token) return;
    this.reset();
    this.token = token;
    if (!token) return;
    this.options = parseOverlay(location?.search ?? "");
    this.stopRead = followOverlay(token, (answer) => {
      this.shared = answer;
      if (!answer) this.stopMedia();
      this.requestUpdate();
    });
  };

  private reset() {
    this.stopRead?.();
    this.stopRead = undefined;
    this.stopMedia();
    this.token = "";
    this.shared = null;
    this.requestUpdate();
  }

  private stopMedia() {
    this.media?.stop();
    this.media = undefined;
  }

  protected override updated() {
    const host = this.querySelector<HTMLElement>(".printers-overlay-media");
    const camera = this.shared?.camera;
    if (!host || !camera) return this.stopMedia();
    orientCamera(host, camera.orientation);
    const fallback = camera.mjpeg_fallback === true;
    if (this.media?.host === host && this.media.kind === camera.kind && this.media.fallback === fallback) return;
    this.stopMedia();
    const stop = playOverlay(host, { camera, token: this.token, fps: this.options.fps });
    this.media = { host, kind: camera.kind, fallback, stop };
  }

  protected override render() {
    if (!this.shared) return nothing;
    const media = this.shared.camera ? html`<div class="overlay-media printers-overlay-media"></div>` : nothing;
    return html`<div class="printers-overlay-output" data-layout=${this.options.layout}>
      ${graphics("printers-overlay", this.shared.data, this.options, media)}
    </div>`;
  }
}

export { PrintersOverlay as element };
