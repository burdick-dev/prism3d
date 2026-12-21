import { useState } from "react";
import { useHomeAssistantApp } from "../../filament/host";
import { Button } from "../../ui";
import { type Registered, tokenAddress } from "./clients";

/** A value to copy into a program, with its own Copy button. */
export function Copyable({
  label,
  value,
  onCopied,
}: {
  label: string;
  value: string;
  onCopied: (said: string) => void;
}) {
  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      onCopied(`${label} copied.`);
    } catch {
      onCopied(`Could not copy the ${label.toLowerCase()}. Select it and copy it instead.`);
    }
  }
  return (
    <div className="shown-value">
      <div>
        <p>{label}</p>
        <code>{value}</code>
      </div>
      <Button type="button" variant="secondary" aria-label={`Copy ${label.toLowerCase()}`} onClick={() => void copy()}>
        Copy
      </Button>
    </div>
  );
}

/** A new client's id, secret and token address, shown once. */
export function ShownSecret({ registered, onDone }: { registered: Registered | null; onDone: () => void }) {
  const [said, setSaid] = useState("");
  const ingress = useHomeAssistantApp();
  if (!registered) return null;
  return (
    <>
      <div className="shown-secret" role="status">
        <p>
          Copy these into {registered.name} now. The secret is not shown again; if it is lost, revoke the client and
          register it again.
        </p>
        <Copyable label="Client id" value={registered.id} onCopied={setSaid} />
        <Copyable label="Secret" value={registered.secret} onCopied={setSaid} />
        {ingress ? (
          <p>
            Use the integration address configured by your administrator for tokens, not the Home Assistant sidebar
            address.
          </p>
        ) : (
          <Copyable label="Token address" value={tokenAddress(window.location.origin)} onCopied={setSaid} />
        )}
        <p className="hint" aria-live="polite">
          {said}
        </p>
      </div>
      <div className="actions">
        <Button type="button" onClick={onDone}>
          Done
        </Button>
      </div>
    </>
  );
}
