import { type ReactNode, useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { Printer } from "../data/printers";
import { send } from "../data/requests";
import type { PrinterPowerReading } from "../data/use-power-readings";
import "./plug-control.css";

type PlugState = "on" | "off";

/** A plug's reported state determines when its meter reading belongs on the card. */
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
  const draw = !plug || state === "on" ? measurePower(power) : null;
  let control: ReactNode;
  if (!plug) {
    if (!power) return null;
    control = <PowerLabel icon={draw ? "off" : "unavailable"} text={draw ? "Power draw" : "Power unavailable"} />;
  } else if (state !== "on" && state !== "off") {
    control = <PowerLabel icon="unavailable" text="Plug unavailable" />;
  } else if (refresh && revision) {
    control = (
      <SwitchAction
        key={revision}
        printer={printer}
        revision={revision}
        state={state}
        refresh={refresh}
        onNotice={onNotice}
      />
    );
  } else {
    control = <PowerLabel icon={state} text={`Power: ${state}`} />;
  }

  return (
    <div className="card-power">
      {control}
      {draw ? <span className="card-power-draw">{draw}</span> : null}
    </div>
  );
}

function measurePower(power: PrinterPowerReading["power"]): string | null {
  const value = power?.state.trim();
  const unit = power?.unit?.trim();
  return value && unit && Number.isFinite(Number(value)) ? `${value} ${unit}` : null;
}

function PowerLabel({ icon, text }: { icon: PlugState | "unavailable"; text: string }) {
  return (
    <span className="card-power-label">
      <PowerIcon variant={icon} />
      {text}
    </span>
  );
}

function PowerIcon({ variant }: { variant: PlugState | "unavailable" | "pending" }) {
  return (
    <svg
      aria-hidden="true"
      className={variant === "on" ? "card-power-icon card-power-icon--on" : "card-power-icon"}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {variant === "pending" ? (
        <path d="M12 3a9 9 0 1 1-9 9" />
      ) : (
        <path
          fill={variant === "on" ? "currentColor" : "none"}
          d={
            variant === "unavailable"
              ? "m10 8 4-5-1 6h7l-4 5m-2 3-4 4 1-7H4l3-4M3 3l18 18"
              : "M14 3 4 14h7l-1 7 10-12h-7l1-6Z"
          }
        />
      )}
    </svg>
  );
}

type PlugControlProps = {
  printer: Printer;
  revision: string;
  state: PlugState;
  refresh: () => void;
  onNotice: (notice: string | null) => void;
};

function SwitchAction({ printer, revision, state, refresh, onNotice }: PlugControlProps) {
  const [action, setAction] = useState<"confirm-off" | PlugState | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  const busy = action === "on" || action === "off";
  const confirming = action === "confirm-off" || action === "off";

  // A reading can invalidate an open confirmation without replacing the focused switch.
  if (action === "confirm-off" && state === "off") setAction(null);
  useEffect(() => {
    if (!confirming && restoreFocus.current) {
      restoreFocus.current = false;
      trigger.current?.focus();
    }
  }, [confirming]);

  async function changePower(next: PlugState) {
    if (busy) return;
    setAction(next);
    onNotice(null);
    const reply = await send(`/api/home-assistant/power/${encodeURIComponent(printer.id)}/switch`, {
      method: "POST",
      body: { state: next, revision },
    });
    setAction(null);
    if (reply?.status !== 204) {
      onNotice(reply?.error ?? "Could not confirm the power change. Check the plug before trying again.");
    }
    refresh();
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        role="switch"
        aria-label={`Plug power for ${printer.name}`}
        aria-checked={state === "on"}
        aria-busy={busy}
        aria-disabled={busy}
        className="card-power-switch"
        onClick={(event) => {
          if (action) return;
          if (state === "on") {
            // Some browsers do not focus a button on click; give the dialog an opener to restore.
            event.currentTarget.focus();
            restoreFocus.current = true;
            setAction("confirm-off");
          } else {
            void changePower("on");
          }
        }}
      >
        <PowerIcon variant={busy ? "pending" : state} />
        <span>{busy ? `Turning ${action}…` : `Power: ${state}`}</span>
      </button>
      {confirming ? (
        <ConfirmDialog
          title={`Turn off ${printer.name}?`}
          confirm="Turn power off"
          busyConfirm="Turning off…"
          notice={null}
          busy={busy}
          onCancel={() => {
            if (!busy) {
              setAction(null);
            }
          }}
          onConfirm={() => void changePower("off")}
        >
          This cuts power at the plug without waiting for the printer to stop or cool. An active print will be
          interrupted and the printer’s cooling fans will stop.
        </ConfirmDialog>
      ) : null}
    </>
  );
}
