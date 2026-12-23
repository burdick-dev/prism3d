import { useEffect, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import type { Printer } from "../../workshop/data/printers";
import { SettingsHeading } from "../heading";
import { type OverlayToken, useOverlayTokens, useRevokeToken } from "./token-api";

function timeLeft(seconds: number) {
  const [size, unit] = seconds > 86400 ? [86400, "day"] : seconds > 3600 ? [3600, "hour"] : [60, "minute"];
  const count = Math.ceil(seconds / size);
  return `${count} ${unit}${count === 1 ? "" : "s"} left`;
}

export function OverlayTokens({ printers }: { printers: Printer[] }) {
  const tokens = useOverlayTokens();
  const [selected, setSelected] = useState<OverlayToken | null>(null);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(timer);
  }, []);
  function printerName(token: OverlayToken) {
    return printers.find((printer) => printer.id === token.printer_id)?.name ?? "Unknown printer";
  }
  return (
    <section className="settings-card overlay-tokens">
      <SettingsHeading title="Overlay tokens">Read-only links · one printer per link</SettingsHeading>
      {tokens.isPending && <p role="status">Loading overlay tokens…</p>}
      {tokens.isError && (
        <>
          <Banner code="read_failed">Could not read overlay tokens. Any tokens shown may be out of date.</Banner>
          <Button type="button" variant="secondary" disabled={tokens.isFetching} onClick={() => void tokens.refetch()}>
            Try again
          </Button>
        </>
      )}
      {tokens.data?.length === 0 && <p>No overlay tokens yet.</p>}
      {tokens.data?.map((token) => {
        const seconds = token.expires_at - now / 1000;
        const inactive = token.revoked ? "Revoked" : seconds <= 0 ? "Expired" : null;
        return (
          <article key={token.id} className="overlay-token">
            <div>
              <strong>{token.label}</strong>
              <p className="quiet">
                {printerName(token)} · {inactive ?? timeLeft(seconds)}
              </p>
            </div>
            {!inactive && (
              <Button
                type="button"
                variant="secondary"
                aria-label={`Revoke ${token.label}`}
                onClick={() => setSelected(token)}
              >
                Revoke
              </Button>
            )}
          </article>
        );
      })}
      {selected && <Revoke token={selected} printer={printerName(selected)} close={() => setSelected(null)} />}
    </section>
  );
}

function Revoke({ token, printer, close }: { token: OverlayToken; printer: string; close: () => void }) {
  const revoke = useRevokeToken();
  return (
    <ConfirmDialog
      title="Revoke overlay token?"
      confirm="Revoke link"
      busyConfirm="Revoking…"
      busy={revoke.isPending}
      notice={revoke.isError ? "Could not revoke this link. Try again." : null}
      noticeCode="revoke_failed"
      onConfirm={() => revoke.mutate(token.id, { onSuccess: close })}
      onCancel={() => {
        if (!revoke.isPending) close();
      }}
    >
      Stop sharing {printer} through “{token.label}”? Existing viewers will lose access.
    </ConfirmDialog>
  );
}
