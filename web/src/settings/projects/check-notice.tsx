import type { SearchProviderInfo } from "../../projects/data/api";
import { Banner } from "../../ui";
import { requestLimit } from "./use-editor";
import type { useProviderCheck } from "./use-provider-check";

/** Why a saved connection cannot be used: the words shown, and a code naming which reason they stand for. */
type Reason = { code: string; message: string };

export function failureReason(provider: SearchProviderInfo, vault: boolean): Reason | null {
  if (!vault) {
    return { code: "vault_disabled", message: "Ask the workshop operator to enable hosted search credentials." };
  }
  if (provider.key_needs_replacement) {
    const message = "Prism3D can’t read your saved key. Replace it to use this provider.";
    return { code: "key_needs_replacement", message };
  }
  return provider.connection_error ? { code: "connection_failed", message: provider.connection_error } : null;
}

export function CheckNotice({ check, reason }: { check: ReturnType<typeof useProviderCheck>; reason: Reason | null }) {
  return (
    <>
      {reason && <Banner code={reason.code}>{reason.message}</Banner>}
      {!reason && check.problem && <Banner code="test_failed">{check.problem}</Banner>}
      {check.result === "rate-limited" && <Banner code="rate_limited">{requestLimit}</Banner>}
      {check.result === "verified" && <p role="status">Connection test passed.</p>}
    </>
  );
}
