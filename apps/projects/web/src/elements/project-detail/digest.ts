import { html, type LitElement, nothing } from "lit";

export class OriginalDigest {
  private result: { hash: string; status: "copied" | "failed" } | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly generation: () => number,
  ) {}

  reset() {
    this.result = undefined;
  }

  render(hash: string) {
    const status = this.result?.hash === hash ? this.result.status : undefined;
    return html`<details class="projects-project-detail-meta"><summary>SHA-256</summary>
      <div class="projects-project-detail-chips"><span class="projects-project-detail-digest">${hash}</span>
        <button type="button" class="projects-project-detail-chip" @click=${() => void this.copy(hash)}>Copy SHA-256</button>
        <p role="status" data-state=${status ?? nothing}>${
          status === "copied"
            ? "SHA-256 copied."
            : status === "failed"
              ? "Could not copy the SHA-256. Select the value and copy it manually."
              : nothing
        }</p>
      </div></details>`;
  }

  private async copy(hash: string) {
    const generation = this.generation();
    let status: "copied" | "failed" = "copied";
    try {
      await navigator.clipboard.writeText(hash);
    } catch {
      status = "failed";
    }
    if (generation === this.generation()) {
      this.result = { hash, status };
      this.host.requestUpdate();
    }
  }
}
