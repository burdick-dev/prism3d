import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { Printer } from "../data/printers";
import { send } from "../data/requests";
import type { PrinterPowerReading } from "../data/use-power-readings";

/** The meter and plug are independent of the printer and of each other. */
export function CardPower({
  printer,
  reading,
  refresh,
  onNotice,
}: {
  printer: Printer;
  reading: PrinterPowerReading;
  refresh?: () => void;
  onNotice: (notice: string | null) => void;
}) {
  const { power, plug_state: plug, revision } = reading;
  const state = plug?.state;
  return (
    <>
      {power ? (
        <span className="card-device-reading">
          {power.state === "unavailable" ? "Power unavailable" : [power.state, power.unit].filter(Boolean).join(" ")}
        </span>
      ) : null}
      {refresh && revision && (state === "on" || state === "off") ? (
        <SwitchAction
          key={`${revision}:${state}`}
          printer={printer}
          revision={revision}
          state={state}
          refresh={refresh}
          onNotice={onNotice}
        />
      ) : plug ? (
        <span className="card-device-reading">Plug {state}</span>
      ) : null}
    </>
  );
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
    <>
      <button
        type="button"
        role="switch"
        aria-label={`Plug power for ${printer.name}`}
        aria-checked={state === "on"}
        aria-busy={busy}
        disabled={busy}
        className="card-switch"
        onClick={(event) => {
          if (next === "off") {
            // Some browsers do not focus a button on click; give the dialog an opener to restore.
            event.currentTarget.focus();
            setConfirming(true);
          } else {
            void changePower();
          }
        }}
      >
        <span aria-hidden="true">Power</span>
        <i aria-hidden="true" />
      </button>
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
          This cuts power at the plug without waiting for the printer to stop or cool. An active print will be
          interrupted and the printer’s cooling fans will stop.
        </ConfirmDialog>
      ) : null}
    </>
  );
}
