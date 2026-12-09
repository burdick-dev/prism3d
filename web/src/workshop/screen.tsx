import { type FormEvent, useState } from "react";
import { Banner } from "../ui";
import { CameraViewsContext, useCameraViews } from "./data/camera-views";
import {
  addPrinter,
  clearPlate,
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
import { formJson, type Outcome } from "./data/requests";
import { useModels } from "./data/use-models";
import { useOneAtATime } from "./data/use-one-at-a-time";
import { usePrinters } from "./data/use-printers";
import { RemoveDialog } from "./dialogs/remove-dialog";
import { StopDialog } from "./dialogs/stop-dialog";
import { AddPrinter } from "./forms/add-printer";
import { EditPrinter } from "./forms/edit-printer";
import { Workshop } from "./workshop";

type View = { kind: "workshop" } | { kind: "add" } | { kind: "edit"; id: string };
type Confirming = { kind: "remove" | "stop"; printer: Printer };

/** The workshop: the printer list, the add and edit forms, and the remove and stop dialogs. */
export function WorkshopScreen() {
  const { printers, error, reload } = usePrinters();
  const models = useModels();
  const { busy, run } = useOneAtATime();
  const [view, setView] = useState<View>({ kind: "workshop" });
  /** A refusal shown on the open form. */
  const [notice, setNotice] = useState<string | null>(null);
  /** A message shown on the list once a form or dialog has closed. */
  const [flash, setFlash] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Confirming | null>(null);
  const [confirmNotice, setConfirmNotice] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [hideOffline, setHideOffline] = useState(false);
  // The light follows a feed outside `run`, so a write already under way doesn't stop it.
  const cameras = useCameraViews(async (printer, which, leaving) => {
    const outcome = await controlPrinter(printer, which, leaving);
    if (leaving) return;
    if (!outcome.ok) setFlash(outcome.notice);
    void reload();
  });

  function show(next: View, message: string | null = null) {
    setNotice(null);
    setFlash(message);
    setView(next);
  }

  function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = formJson(event.currentTarget);
    run(async () => {
      const outcome = await addPrinter(body);
      if (!outcome.ok) return setNotice(outcome.notice);
      show({ kind: "workshop" });
      void reload();
    });
  }

  function save(id: string, event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = formJson(event.currentTarget, ["forget_token", "forget_camera"]);
    run(async () => {
      const outcome = await savePrinter(id, body);
      if (!outcome.ok && !outcome.gone) return setNotice(outcome.notice);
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

  /** Sets a heater; the setter shows the outcome, and the list reloads to show the new target. */
  async function heat(printer: Printer, heater: string, target: number) {
    const outcome = await setTemperature(printer, heater, target);
    if (outcome.ok || outcome.gone) void reload();
    return outcome;
  }

  /** Sets a fan or the air duct; the card shows a refusal, and the list reloads. */
  async function blow(printer: Printer, fan: string, percent: number) {
    const outcome = await setFan(printer, fan, percent);
    if (outcome.ok || outcome.gone) void reload();
    return outcome;
  }
  async function duct(printer: Printer, mode: number) {
    const outcome = await setAirDuct(printer, mode);
    if (outcome.ok || outcome.gone) void reload();
    return outcome;
  }

  /** Moves the toolhead or homes it; the panel shows a refusal, and the list reloads. */
  async function move(request: () => Promise<Outcome>) {
    const outcome = await request();
    if (outcome.ok || outcome.gone) void reload();
    return outcome;
  }

  const editing = view.kind === "edit" ? printers?.find((printer) => printer.id === view.id) : undefined;

  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      {flash && view.kind === "workshop" ? <Banner>{flash}</Banner> : null}
      {view.kind === "add" ? (
        <AddPrinter
          models={models}
          notice={notice}
          busy={busy}
          onCancel={() => show({ kind: "workshop" })}
          onSubmit={connect}
        />
      ) : editing ? (
        <EditPrinter
          key={editing.id}
          printer={editing}
          models={modelsLike(models, editing)}
          notice={notice}
          busy={busy}
          onCancel={() => show({ kind: "workshop" })}
          onSubmit={(event) => save(editing.id, event)}
        />
      ) : (
        <CameraViewsContext.Provider value={cameras}>
          <Workshop
            printers={printers}
            query={query}
            hideOffline={hideOffline}
            onQuery={setQuery}
            onHideOffline={setHideOffline}
            onAdd={() => show({ kind: "add" })}
            actionsFor={(printer) => ({
              busy,
              onEdit: () => show({ kind: "edit", id: printer.id }),
              onRemove: () => confirm("remove", printer),
              onStop: () => confirm("stop", printer),
              onControl: (which) => control(printer, which),
              onSetTemperature: (heater, target) => heat(printer, heater, target),
              onSetFan: (fan, percent) => blow(printer, fan, percent),
              onSetAirDuct: (mode) => duct(printer, mode),
              onJog: (axis, distance) => move(() => jog(printer, axis, distance)),
              onHome: () => move(() => home(printer)),
              onPlateCleared: () => move(() => clearPlate(printer)),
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
