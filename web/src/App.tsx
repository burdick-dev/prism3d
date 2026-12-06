import { useEffect, useState, type FormEvent } from "react";
import { AddPrinter } from "./add-printer";
import type { Printer } from "./printers";
import { Shell } from "./shell";
import { Banner } from "./ui";
import { Workshop } from "./workshop";

type View = "workshop" | "add";

export function App() {
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [failed, setFailed] = useState(new URLSearchParams(window.location.search).has("failed"));
  const [view, setView] = useState<View>(failed ? "add" : "workshop");
  const [query, setQuery] = useState("");
  const [hideOffline, setHideOffline] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stop = false;
    async function load() {
      const response = await fetch("/api/printers", { credentials: "same-origin" });
      if (response.status === 401) {
        window.location.assign("/login?next=/");
        return;
      }
      if (!response.ok) {
        if (!stop) setError("The printer list could not be read.");
        return;
      }
      const body = (await response.json()) as Printer[];
      if (!stop) {
        setPrinters(body);
        setError(null);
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
    const response = await fetch("/api/printers", {
      method: "POST",
      body: new FormData(event.currentTarget),
      credentials: "same-origin",
      redirect: "manual",
    });
    const location = response.headers.get("location") ?? "";
    if (location.includes("failed=1") || response.status >= 400) {
      setFailed(true);
      setView("add");
      return;
    }
    setFailed(false);
    setView("workshop");
    window.history.replaceState(null, "", "/");
  }

  return (
    <Shell>
      {error ? <Banner>{error}</Banner> : null}
      {view === "add" ? (
        <AddPrinter failed={failed} onCancel={() => setView("workshop")} onSubmit={connect} />
      ) : (
        <Workshop
          printers={printers}
          query={query}
          hideOffline={hideOffline}
          onQuery={setQuery}
          onHideOffline={setHideOffline}
          onAdd={() => {
            setFailed(false);
            setView("add");
          }}
        />
      )}
    </Shell>
  );
}
