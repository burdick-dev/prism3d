import { useEffect, useState } from "react";
import { useAccess } from "../access";
import { Banner } from "../ui";
import { canOperate } from "./data/access";
import type { PrinterDraft } from "./data/bambu-setup";
import { CameraViewsContext, useCameraViews } from "./data/camera-views";
import { startChanges } from "./data/changes";
import { initialFleetView } from "./data/fleet";
import {
  addPrinter,
  clearPlate,
  controlCameraLight,
  controlPrinter,
  home,
  jog,
  removePrinter,
  savePrinter,
  setAirDuct,
  setFan,
  setTemperature,
} from "./data/printer-api";
import { type Control, modelsLike, type Printer } from "./data/printers";
import type { Outcome } from "./data/requests";
import { useFleetDisplay } from "./data/use-fleet-display";
import { useModels } from "./data/use-models";
import { useOneAtATime } from "./data/use-one-at-a-time";
import { usePrinters } from "./data/use-printers";
import { RemoveDialog } from "./dialogs/remove-dialog";
import { StopDialog } from "./dialogs/stop-dialog";
import { AddPrinter } from "./forms/add-printer";
import { AddPrusa } from "./forms/add-prusa";
import { EditPrinter } from "./forms/edit-printer";
import { Workshop } from "./workshop";

type View = { kind: "workshop" } | { kind: "add" } | { kind: "edit" | "link"; id: string };
type Confirming = { kind: "remove" | "stop"; printer: Printer };

export function WorkshopScreen() {
  const access = useAccess();
  // AddPrusa consumes the return parameters. Open the fleet afresh after review.
  const [returning, setReturning] = useState(
    () => window.location.pathname === "/" && new URLSearchParams(window.location.search).has("prusa"),
  );
  if (returning && access.role === "admin") return <AddPrusa onCancel={() => setReturning(false)} />;
  return <FleetScreen />;
}

/** The workshop: the printer list, the add and edit forms, and the remove and stop dialogs. */
function FleetScreen() {
  const access = useAccess();
  const { printers, error, reload } = usePrinters();
  useEffect(() => startChanges(), []);
  const models = useModels();
  const { busy, run } = useOneAtATime();
  const [view, setView] = useState<View>({ kind: "workshop" });
  /** A refusal shown on the open form. */
  const [notice, setNotice] = useState<string | null>(null);
  /** A message shown on the list once a form or dialog has closed. */
  const [flash, setFlash] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Confirming | null>(null);
  const [confirmNotice, setConfirmNotice] = useState<string | null>(null);
  const [fleet, setFleet] = useState(initialFleetView);
  const display = useFleetDisplay();
  // The light follows a feed outside `run`, so a write already under way doesn't stop it.
  const cameras = useCameraViews(async (printer, which, leaving) => {
    const current = printers?.find(({ id }) => id === printer.id);
    if (!current || !canOperate(access, current)) return false;
    const outcome = await controlCameraLight(printer, which, leaving);
    if (outcome && !leaving) {
      if (!outcome.ok) setFlash(outcome.notice);
      void reload();
    }
    return outcome?.ok === true;
  });

  function show(next: View, message: string | null = null) {
    setNotice(null);
    setFlash(message);
    setView(next);
  }

  function connect(body: PrinterDraft, onRefused?: () => void) {
    run(async () => {
      setNotice(null);
      const outcome = await addPrinter(body);
      if (!outcome.ok) {
        onRefused?.();
        return setNotice(outcome.notice);
      }
      show({ kind: "workshop" });
      void reload();
    });
  }

  function save(id: string, body: PrinterDraft, onRefused?: () => void) {
    run(async () => {
      setNotice(null);
      const outcome = await savePrinter(id, body);
      if (!outcome.ok && !outcome.gone) {
        onRefused?.();
        return setNotice(outcome.notice);
      }
      show({ kind: "workshop" }, outcome.ok ? null : outcome.notice);
      void reload();
    });
  }

  function confirm(kind: Confirming["kind"], printer: Printer) {
    setFlash(null);
    setConfirmNotice(null);
    setConfirming({ kind, printer });
  }

  function remove(printer: Printer) {
    run(async () => {
      const outcome = await removePrinter(printer);
      if (!outcome.ok) return setConfirmNotice(outcome.notice);
      setConfirming(null);
      void reload();
    });
  }

  /** Sends a control. A refusal shows on the workshop, or in the stop dialog when it is open. */
  function control(printer: Printer, which: Control) {
    run(async () => {
      const outcome = await controlPrinter(printer, which);
      if (!outcome.ok && which === "stop" && !outcome.gone) return setConfirmNotice(outcome.notice);
      setConfirming(null);
      setFlash(outcome.ok ? null : outcome.notice);
      void reload();
    });
  }

  /**
   * Sends a write the card or panel shows the outcome of: a refusal stays there, and the list
   * reloads once it took or the printer is gone.
   */
  async function write(request: () => Promise<Outcome>) {
    const outcome = await request();
    if (outcome.ok || outcome.gone) void reload();
    return outcome;
  }

  const selected = "id" in view ? printers?.find((printer) => printer.id === view.id) : undefined;
  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      {flash && view.kind === "workshop" ? <Banner>{flash}</Banner> : null}
      {view.kind === "link" && selected ? (
        <AddPrusa localTarget={{ id: selected.id, name: selected.name }} onCancel={() => show({ kind: "workshop" })} />
      ) : view.kind === "add" ? (
        <AddPrinter
          models={models}
          notice={notice}
          busy={busy}
          onCancel={() => show({ kind: "workshop" })}
          onSubmit={connect}
        />
      ) : selected ? (
        <EditPrinter
          key={selected.id}
          printer={selected}
          models={modelsLike(models, selected)}
          notice={notice}
          busy={busy}
          onCancel={() => show({ kind: "workshop" })}
          onSubmit={(body, onRefused) => save(selected.id, body, onRefused)}
        />
      ) : (
        <CameraViewsContext.Provider value={cameras}>
          <Workshop
            printers={printers}
            models={models}
            view={fleet}
            onLinkCloud={(id) => show({ kind: "link", id })}
            display={display}
            onChange={(change) => setFleet((current) => ({ ...current, ...change }))}
            onAdd={() => show({ kind: "add" })}
            actionsFor={(printer) => ({
              busy,
              onEdit: access.role === "admin" ? () => show({ kind: "edit", id: printer.id }) : undefined,
              onRemove: () => confirm("remove", printer),
              onStop: () => confirm("stop", printer),
              onControl: (which) => control(printer, which),
              onSetTemperature: (heater, target) => write(() => setTemperature(printer, heater, target)),
              onSetFan: (fan, percent) => write(() => setFan(printer, fan, percent)),
              onSetAirDuct: (mode) => write(() => setAirDuct(printer, mode)),
              onJog: (axis, distance) => write(() => jog(printer, axis, distance)),
              onHome: () => write(() => home(printer)),
              onPlateCleared: () => write(() => clearPlate(printer)),
            })}
          />
        </CameraViewsContext.Provider>
      )}
      {confirming?.kind === "remove" ? (
        <RemoveDialog
          printer={confirming.printer}
          notice={confirmNotice}
          busy={busy}
          onCancel={() => setConfirming(null)}
          onConfirm={() => remove(confirming.printer)}
        />
      ) : null}
      {confirming?.kind === "stop" ? (
        <StopDialog
          printer={confirming.printer}
          notice={confirmNotice}
          busy={busy}
          onCancel={() => setConfirming(null)}
          onConfirm={() => control(confirming.printer, "stop")}
        />
      ) : null}
    </>
  );
}
