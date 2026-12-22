import { useState } from "react";
import { Button } from "../../ui";

const said = {
  copied: "SHA-256 copied.",
  failed: "Could not copy the SHA-256. Select the value and copy it manually.",
};

export function OriginalDigest({ sha256 }: { sha256: string }) {
  const [status, setStatus] = useState<keyof typeof said | undefined>();
  async function copy() {
    try {
      await navigator.clipboard.writeText(sha256);
      setStatus("copied");
    } catch {
      setStatus("failed");
    }
  }

  return (
    <details className="library-file-meta">
      <summary>SHA-256</summary>
      <div className="project-chips">
        <span>{sha256}</span>
        <Button type="button" className="project-chip" onClick={() => void copy()}>
          Copy SHA-256
        </Button>
        <p role="status" data-state={status}>
          {status && said[status]}
        </p>
      </div>
    </details>
  );
}
