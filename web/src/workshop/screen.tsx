import { useEffect, useState, type FormEvent } from "react";
import { loginPath } from "../sign-in/flow";
import { Banner } from "../ui";
import { AddPrinter } from "./add-printer";
import type { Printer, PrinterModel } from "./printers";
import { Workshop } from "./workshop";

type View = "workshop" | "add";

const rejected = "The printer could not be reached. Nothing was saved.";
const needsKey = "Moonraker authorization is on. Enter the API key.";
const lost = "The connection was lost. Check the printer list before trying again.";
const unread = "The printer list could not be read.";

function openedNotice(): string | null {
  const failed = new URLSearchParams(window.location.search).get("failed");
  if (failed === "token") return needsKey;
  if (failed) return rejected;
  return null;
}

export function WorkshopScreen() {
  const openedFailed = openedNotice() !== null;
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [notice, setNotice] = useState<string | null>(openedNotice());
  const [view, setView] = useState<View>(openedFailed ? "add" : "workshop");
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

  useEffect(() => {
    let stop = false;
    async function load() {
      try {
        const response = await fetch("/api/printers", { credentials: "same-origin" });
        if (response.status === 401) {
          window.location.assign(loginPath("/"));
          return;
        }
        if (!response.ok) {
          if (!stop) setError(unread);
          return;
        }
        const body = (await response.json()) as Printer[];
        if (!stop) {
          setPrinters(body);
          setError(null);
        }
      } catch {
        if (!stop) setError(unread);
      }
    }
    void load();
    const timer = window.setInterval(() => void load(), 2000);
    return () => {
      stop = true;
      window.clearInterval(timer);
    };
  }, []);

  async function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = new URLSearchParams();
    for (const [key, value] of new FormData(event.currentTarget)) {
      body.set(key, String(value));
    }
    try {
      const response = await fetch("/api/printers", {
        method: "POST",
        headers: {
          Accept: "application/json",
          "Content-Type": "application/x-www-form-urlencoded",
        },
        body,
        credentials: "same-origin",
      });
      if (!response.ok) {
        const body =
          response.status === 422 ? ((await response.json().catch(() => null)) as { error?: string } | null) : null;
        setNotice(body?.error === "token" ? needsKey : rejected);
        setView("add");
        return;
      }
    } catch {
      setNotice(lost);
      setView("add");
      return;
    }
    setNotice(null);
    setView("workshop");
    window.history.replaceState(null, "", "/");
  }

  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      {view === "add" ? (
        <AddPrinter models={models} notice={notice} onCancel={() => setView("workshop")} onSubmit={connect} />
      ) : (
        <Workshop
          printers={printers}
          query={query}
          hideOffline={hideOffline}
          onQuery={setQuery}
          onHideOffline={setHideOffline}
          onAdd={() => {
            setNotice(null);
            setView("add");
          }}
        />
      )}
    </>
  );
}
