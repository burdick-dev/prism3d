import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import type { Printer } from "../data/printers";
import { send } from "../data/requests";

const idleStates = new Set(["standby", "complete", "cancelled"]);

export function PlugControl(props: PlugControlProps) {
  const { printer, state } = props;
  if (state === "on" && (printer.status !== "connected" || !idleStates.has(printer.job_state ?? ""))) {
    return <p className="power-actions hint">You can turn power off once the printer reports it is idle.</p>;
  }
  return <SwitchAction {...props} />;
}

type PlugControlProps = {
  printer: Printer;
  revision: string;
  state: "on" | "off";
  refresh: () => void;
};

function SwitchAction({ printer, revision, state, refresh }: PlugControlProps) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const next = state === "on" ? "off" : "on";

  async function changePower() {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    const reply = await send(`/api/home-assistant/power/${encodeURIComponent(printer.id)}/switch`, {
      method: "POST",
      body: { state: next, revision },
    });
    setBusy(false);
    refresh();
    if (reply?.status === 204) {
      setConfirming(false);
    } else {
      setNotice(reply?.error ?? "Could not confirm the power change. Check the plug before trying again.");
    }
  }

  return (
    <div className="power-actions">
      {notice && !confirming ? <Banner>{notice}</Banner> : null}
      <Button
        type="button"
        variant="secondary"
        disabled={busy}
        onClick={() => {
          if (next === "off") {
            setNotice(null);
            setConfirming(true);
          } else {
            void changePower();
          }
        }}
      >
        {busy && !confirming ? "Turning power on…" : `Turn power ${next}`}
      </Button>
      {confirming ? (
        <ConfirmDialog
          title={`Turn off ${printer.name}?`}
          confirm="Turn power off"
          busyConfirm="Turning power off…"
          notice={notice}
          busy={busy}
          onCancel={() => {
            if (!busy) {
              setConfirming(false);
              setNotice(null);
            }
          }}
          onConfirm={() => void changePower()}
        >
          This cuts power at the plug. Make sure the printer has cooled and any filament drying is finished.
        </ConfirmDialog>
      ) : null}
    </div>
  );
}
