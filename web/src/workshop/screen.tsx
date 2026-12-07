import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { loginPath } from "../sign-in/flow";
import { Banner } from "../ui";
import { type Control, modelsLike, type Printer, type PrinterModel } from "./data/printers";
import { controlOutcome, formJson, notices, type Outcome, removedOutcome, savedOutcome, send } from "./data/requests";
import { RemoveDialog } from "./dialogs/remove-dialog";
import { StopDialog } from "./dialogs/stop-dialog";
import { AddPrinter } from "./forms/add-printer";
import { EditPrinter } from "./forms/edit-printer";
import { Workshop } from "./workshop";

type View = { kind: "workshop" } | { kind: "add" } | { kind: "edit"; id: string };
type Confirming = { kind: "remove" | "stop"; printer: Printer };
const lostOutcome: Outcome = { ok: false, notice: notices.lost };

export function WorkshopScreen() {
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const [view, setView] = useState<View>({ kind: "workshop" });
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState<Confirming | null>(null);
  const [confirmNotice, setConfirmNotice] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [hideOffline, setHideOffline] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [models, setModels] = useState<PrinterModel[] | null>(null);
  // Each load is numbered so a slow, older response cannot replace a newer list.
  const latest = useRef(0);

  useEffect(() => {
    fetch("/api/printer-models", { credentials: "same-origin" })
      .then((response) => (response.ok ? (response.json() as Promise<PrinterModel[]>) : []))
      .then(setModels)
      .catch(() => setModels([]));
  }, []);

  const load = useCallback(async () => {
    const ticket = ++latest.current;
    try {
      const response = await fetch("/api/printers", { credentials: "same-origin" });
      if (ticket !== latest.current) return;
      if (response.status === 401) {
        window.location.assign(loginPath("/"));
        return;
      }
      if (!response.ok) {
        setError(notices.unread);
        return;
      }
      const body = (await response.json()) as Printer[];
      if (ticket !== latest.current) return;
      setPrinters(body);
      setError(null);
    } catch {
      if (ticket === latest.current) setError(notices.unread);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 2000);
    return () => window.clearInterval(timer);
  }, [load]);

  function show(next: View, message: string | null = null) {
    setNotice(null);
    setFlash(message);
    setView(next);
  }

  /** Runs one write at a time; the buttons that start one are disabled while it runs. */
  async function write<T>(work: () => Promise<T>) {
    if (busy) return;
    setBusy(true);
    try {
      return await work();
    } finally {
      setBusy(false);
    }
  }

  function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = formJson(event.currentTarget);
    void write(async () => {
      const sent = await send("/api/printers", { method: "POST", body });
      if (!sent) return setNotice(notices.lost);
      const outcome = savedOutcome(sent.status, sent.error);
      if (!outcome.ok) return setNotice(outcome.notice);
      show({ kind: "workshop" });
      void load();
    });
  }

  function save(id: string, event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = formJson(event.currentTarget, ["forget_token"]);
    void write(async () => {
      const sent = await send(`/api/printers/${id}`, { method: "POST", body });
      if (!sent) return setNotice(notices.lost);
      const outcome = savedOutcome(sent.status, sent.error);
      if (!outcome.ok && !outcome.gone) return setNotice(outcome.notice);
      show({ kind: "workshop" }, outcome.ok ? null : outcome.notice);
      void load();
    });
  }

  function confirm(kind: Confirming["kind"], printer: Printer) {
    setFlash(null);
    setConfirmNotice(null);
    setConfirming({ kind, printer });
  }

  function remove(printer: Printer) {
    void write(async () => {
      const sent = await send(`/api/printers/${printer.id}`, { method: "DELETE" });
      if (!sent) return setConfirmNotice(notices.lost);
      const outcome = removedOutcome(sent.status, sent.error, printer.name);
      if (!outcome.ok) return setConfirmNotice(outcome.notice);
      setConfirming(null);
      void load();
    });
  }

  /** Sends a control. A refusal shows on the workshop, or in the stop dialog when it is open. */
  function control(printer: Printer, which: Control) {
    void write(async () => {
      const sent = await send(`/api/printers/${printer.id}/controls`, { method: "POST", body: { control: which } });
      const outcome = sent ? controlOutcome(sent.status, sent.error, printer.name) : lostOutcome;
      if (!outcome.ok && which === "stop" && !outcome.gone) return setConfirmNotice(outcome.notice);
      setConfirming(null);
      setFlash(outcome.ok ? null : outcome.notice);
      void load();
    });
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
          })}
        />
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
