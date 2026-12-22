import { type MouseEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { Printer } from "../data/printers";
import { send } from "../data/requests";
import type { PrinterPowerReading } from "../data/use-power-readings";
import "./plug-control.css";
import { PrinterSvg } from "./printer-glyph";

type PlugState = "on" | "off";
type PowerStatus = { icon: "on" | "off" | "unavailable" | "pending"; text: string };

const plugStatus = {
  on: { icon: "on", text: "Power: on" },
  off: { icon: "off", text: "Power: off" },
  unavailable: { icon: "unavailable", text: "Plug unavailable" },
} satisfies Record<PlugState | "unavailable", PowerStatus>;

const pendingStatus = {
  on: { icon: "pending", text: "Turning on…" },
  off: { icon: "pending", text: "Turning off…" },
} satisfies Record<PlugState, PowerStatus>;

/** The command belongs to the card; the switch and its confirmation belong to a binding. */
export function CardPower({
  printer,
  reading,
  refresh,
  onNotice,
}: {
  printer: Printer;
  reading: PrinterPowerReading;
  refresh?: (() => void) | undefined;
  onNotice: (notice: string | null) => void;
}) {
  const { pending, changePower } = usePlugCommand(printer.id, onNotice);
  const { power, plug_state: plug, revision } = reading;
  if (!plug) return <PowerMeter power={power} />;

  const state = reportedPlugState(plug.state);
  const draw = state === "on" ? measurePower(power) : null;
  const target = switchTarget(state, revision, refresh);
  return (
    <PowerReading draw={draw}>
      {target ? (
        <SwitchAction
          key={target.revision}
          name={printer.name}
          state={target.state}
          pending={pending}
          onChange={(next) => changePower({ state: next, revision: target.revision }, target.refresh)}
        />
      ) : (
        <PowerLabel {...plugStatus[state]} />
      )}
    </PowerReading>
  );
}

function switchTarget(state: PlugState | "unavailable", revision?: string, refresh?: () => void) {
  if (state === "unavailable" || !revision || !refresh) return null;
  return { state, revision, refresh };
}

function reportedPlugState(state: string): PlugState | "unavailable" {
  return state === "on" || state === "off" ? state : "unavailable";
}

function PowerMeter({ power }: { power: PrinterPowerReading["power"] }) {
  if (!power) return null;
  const draw = measurePower(power);
  const status: PowerStatus = draw
    ? { icon: "off", text: "Power draw" }
    : { icon: "unavailable", text: "Power unavailable" };
  return (
    <PowerReading draw={draw}>
      <PowerLabel {...status} />
    </PowerReading>
  );
}

function PowerReading({ children, draw }: { children: ReactNode; draw: string | null }) {
  return (
    <div className="card-power">
      {children}
      {draw ? <span className="card-power-draw">{draw}</span> : null}
    </div>
  );
}

function measurePower(power: PrinterPowerReading["power"]): string | null {
  const value = power?.state.trim();
  const unit = power?.unit?.trim();
  return value && unit && Number.isFinite(Number(value)) ? `${value} ${unit}` : null;
}

function PowerLabel({ icon, text }: PowerStatus) {
  return (
    <span className="card-power-label">
      <PowerIcon variant={icon} />
      {text}
    </span>
  );
}

const bolt = "M14 3 4 14h7l-1 7 10-12h-7l1-6Z";
const powerPaths: Record<PowerStatus["icon"], string> = {
  on: bolt,
  off: bolt,
  unavailable: "m10 8 4-5-1 6h7l-4 5m-2 3-4 4 1-7H4l3-4M3 3l18 18",
  pending: "M12 3a9 9 0 1 1-9 9",
};

function PowerIcon({ variant }: { variant: PowerStatus["icon"] }) {
  return (
    <PrinterSvg className="card-power-icon">
      <path d={powerPaths[variant]} data-variant={variant} />
    </PrinterSvg>
  );
}

function usePlugCommand(printerId: string, onNotice: (notice: string | null) => void) {
  const [pending, setPending] = useState<PlugState | null>(null);
  const inFlight = useRef(false);

  function changePower(command: { state: PlugState; revision: string }, refresh: () => void) {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(command.state);
    onNotice(null);
    return send(`/api/home-assistant/power/${encodeURIComponent(printerId)}/switch`, {
      method: "POST",
      body: command,
    }).then((reply) => {
      if (reply?.status !== 204) {
        onNotice(reply?.error ?? "Could not confirm the power change. Check the plug before trying again.");
      }
      refresh();
      inFlight.current = false;
      setPending(null);
    });
  }

  return { pending, changePower };
}

type SwitchActionProps = {
  name: string;
  state: PlugState;
  pending: PlugState | null;
  onChange: (next: PlugState) => Promise<void> | undefined;
};

function SwitchAction({ name, state, pending, onChange }: SwitchActionProps) {
  const [confirmingOff, setConfirmingOff] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const wasConfirming = useRef(false);
  const busy = pending !== null;
  const on = state === "on";
  const status = pending ? pendingStatus[pending] : plugStatus[state];

  // A fresh off reading invalidates the prompt, but not an already submitted command.
  if (confirmingOff && !busy && !on) setConfirmingOff(false);

  useEffect(() => {
    // Restore the switch after the dialog closes, even if its Cancel button took focus on mount.
    if (!confirmingOff && wasConfirming.current) trigger.current?.focus();
    wasConfirming.current = confirmingOff;
  }, [confirmingOff]);

  function requestToggle(event: MouseEvent<HTMLButtonElement>) {
    if (busy || confirmingOff) return;
    if (on) {
      // Some browsers do not focus a button on click; give the dialog an opener to restore.
      event.currentTarget.focus();
      setConfirmingOff(true);
    } else {
      void onChange("on");
    }
  }

  function cancelPowerOff() {
    if (!busy) setConfirmingOff(false);
  }

  function confirmPowerOff() {
    void onChange("off")?.then(() => setConfirmingOff(false));
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        role="switch"
        aria-label={`Plug power for ${name}`}
        aria-checked={on}
        aria-busy={busy}
        aria-disabled={busy}
        className="card-power-switch"
        onClick={requestToggle}
      >
        <PowerIcon variant={status.icon} />
        <span>{status.text}</span>
      </button>
      {confirmingOff ? (
        <ConfirmDialog
          title={`Turn off ${name}?`}
          confirm="Turn power off"
          busyConfirm={pendingStatus.off.text}
          notice={null}
          busy={busy}
          onCancel={cancelPowerOff}
          onConfirm={confirmPowerOff}
        >
          This cuts power at the plug without waiting for the printer to stop or cool. An active print will be
          interrupted and the printer’s cooling fans will stop.
        </ConfirmDialog>
      ) : null}
    </>
  );
}
