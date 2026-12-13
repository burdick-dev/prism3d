import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Button } from "../../ui";
import type { Printer } from "../data/printers";
import { send } from "../data/requests";

const idleStates = new Set(["standby", "complete", "cancelled"]);

export function PlugControl(props: PlugControlProps) {
  const { printer, state } = props;
  if (state === "on" && printer.model.protocol === "bambu") {
    return <p className="power-actions hint">Prism3D can’t verify when Bambu manual motion has stopped.</p>;
  }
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
  onNotice: (notice: string | null) => void;
};

function SwitchAction({ printer, revision, state, refresh, onNotice }: PlugControlProps) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const next = state === "on" ? "off" : "on";

  async function changePower() {
    if (busy) return;
    setBusy(true);
    onNotice(null);
    const reply = await send(`/api/home-assistant/power/${encodeURIComponent(printer.id)}/switch`, {
      method: "POST",
      body: { state: next, revision },
    });
    setBusy(false);
    setConfirming(false);
    if (reply?.status !== 204) {
      onNotice(reply?.error ?? "Could not confirm the power change. Check the plug before trying again.");
    }
    refresh();
  }

  return (
    <div className="power-actions">
      <Button
        type="button"
        variant="secondary"
        disabled={busy}
        onClick={() => {
          if (next === "off") {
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
          notice={null}
          busy={busy}
          onCancel={() => {
            if (!busy) {
              setConfirming(false);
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
