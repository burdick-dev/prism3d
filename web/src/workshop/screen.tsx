import { useCallback, useEffect, useState, type FormEvent } from "react";
import { loginPath } from "../sign-in/flow";
import { Banner } from "../ui";
import { AddPrinter } from "./add-printer";
import { EditPrinter } from "./edit-printer";
import type { Printer, PrinterModel } from "./printers";
import { RemoveDialog } from "./remove-dialog";
import { formBody, notices, removedOutcome, savedOutcome, send } from "./requests";
import { Workshop } from "./workshop";

type View = { kind: "workshop" } | { kind: "add" } | { kind: "edit"; id: string };

const formHeaders = { "Content-Type": "application/x-www-form-urlencoded" };

function openedNotice(): string | null {
  const failed = new URLSearchParams(window.location.search).get("failed");
  if (failed === "token") return notices.needsKey;
  if (failed) return notices.unreachable;
  return null;
}

export function WorkshopScreen() {
  const opened = openedNotice();
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [notice, setNotice] = useState<string | null>(opened);
  const [view, setView] = useState<View>(opened ? { kind: "add" } : { kind: "workshop" });
  const [removing, setRemoving] = useState<Printer | null>(null);
  const [removeNotice, setRemoveNotice] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [hideOffline, setHideOffline] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [models, setModels] = useState<PrinterModel[]>([]);

  useEffect(() => {
    fetch("/api/printer-models", { credentials: "same-origin" })
      .then((response) => (response.ok ? (response.json() as Promise<PrinterModel[]>) : []))
      .then(setModels)
      .catch(() => setModels([]));
  }, []);

  const load = useCallback(async () => {
    try {
      const response = await fetch("/api/printers", { credentials: "same-origin" });
      if (response.status === 401) {
        window.location.assign(loginPath("/"));
        return;
      }
      if (!response.ok) {
        setError(notices.unread);
        return;
      }
      setPrinters((await response.json()) as Printer[]);
      setError(null);
    } catch {
      setError(notices.unread);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 2000);
    return () => window.clearInterval(timer);
  }, [load]);

  function show(next: View) {
    setNotice(null);
    setView(next);
    window.history.replaceState(null, "", "/");
  }

  async function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const sent = await send("/api/printers", { method: "POST", headers: formHeaders, body: formBody(event.currentTarget) });
    if (!sent) return setNotice(notices.lost);
    const outcome = savedOutcome(sent.status, sent.error);
    if (!outcome.ok) return setNotice(outcome.notice);
    show({ kind: "workshop" });
    void load();
  }

  async function save(id: string, event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const sent = await send(`/api/printers/${id}`, { method: "POST", headers: formHeaders, body: formBody(event.currentTarget) });
    if (!sent) return setNotice(notices.lost);
    const outcome = savedOutcome(sent.status, sent.error);
    if (!outcome.ok && !outcome.gone) return setNotice(outcome.notice);
    show({ kind: "workshop" });
    void load();
  }

  async function remove(printer: Printer) {
    const sent = await send(`/api/printers/${printer.id}`, { method: "DELETE" });
    if (!sent) return setRemoveNotice(notices.lost);
    const outcome = removedOutcome(sent.status, sent.error, printer.name);
    if (!outcome.ok) return setRemoveNotice(outcome.notice);
    setRemoving(null);
    void load();
  }

  const editing = view.kind === "edit" ? printers?.find((printer) => printer.id === view.id) : undefined;

  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      {view.kind === "add" ? (
        <AddPrinter models={models} notice={notice} onCancel={() => show({ kind: "workshop" })} onSubmit={connect} />
      ) : editing ? (
        <EditPrinter
          key={editing.id}
          printer={editing}
          models={models}
          notice={notice}
          onCancel={() => show({ kind: "workshop" })}
          onSubmit={(event) => void save(editing.id, event)}
        />
      ) : (
        <Workshop
          printers={printers}
          query={query}
          hideOffline={hideOffline}
          onQuery={setQuery}
          onHideOffline={setHideOffline}
          onAdd={() => show({ kind: "add" })}
          onEdit={(printer) => show({ kind: "edit", id: printer.id })}
          onRemove={(printer) => {
            setRemoveNotice(null);
            setRemoving(printer);
          }}
        />
      )}
      {removing ? (
        <RemoveDialog
          printer={removing}
          notice={removeNotice}
          onCancel={() => setRemoving(null)}
          onConfirm={() => void remove(removing)}
        />
      ) : null}
    </>
  );
}
