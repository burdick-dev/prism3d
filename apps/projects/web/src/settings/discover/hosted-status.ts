import { html, nothing } from "lit";
import { banner } from "../ui";
import type { SearchProvider } from "./api";
import { requestLimit } from "./editor";

export type CheckResult = "verified" | "rate-limited" | "failed";

export function checkedTime(seconds: number, inline: boolean) {
  const checked = new Date(seconds * 1000);
  if (!Number.isFinite(checked.getTime())) return nothing;
  return html`<time class="projects-settings-checked-time ${inline ? "projects-settings-connection-time" : ""}"
    datetime=${checked.toISOString()}>Checked
    ${checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</time>`;
}

export function failureReason(provider: SearchProvider, vault: boolean) {
  if (!vault) {
    return { code: "vault_disabled", message: "Ask the workshop operator to enable hosted search credentials." };
  }
  if (provider.key_needs_replacement) {
    return {
      code: "key_needs_replacement",
      message: "Prism3D can’t read your saved key. Replace it to use this provider.",
    };
  }
  return provider.connection_error ? { code: "connection_failed", message: provider.connection_error } : undefined;
}

export function checkNotice(status: CheckResult | undefined, reason: ReturnType<typeof failureReason>) {
  return html`${reason ? banner(reason.code, reason.message) : nothing}
    ${!reason && status === "failed" ? banner("test_failed", "Could not test the connection. Try again.") : nothing}
    ${status === "rate-limited" ? banner("rate_limited", requestLimit) : nothing}
    ${status === "verified" ? html`<p role="status" data-state="verified">Connection test passed.</p>` : nothing}`;
}

export function providerLinks({ key_url, terms_url }: SearchProvider) {
  return html`<div class="projects-settings-actions">
    ${httpsLink(key_url, "Get an API key")}${httpsLink(terms_url, "Terms")}
  </div>`;
}

function httpsLink(url: string | null, label: string) {
  if (!url || URL.parse(url)?.protocol !== "https:") return nothing;
  return html`<a class="external-link" href=${url} target="_blank" rel="noreferrer">${label} <span aria-hidden="true">↗</span></a>`;
}
