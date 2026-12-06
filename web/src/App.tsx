import { useEffect, useState, type FormEvent } from "react";
import { AddPrinter } from "./add-printer";
import type { Printer } from "./printers";
import { Settings } from "./settings";
import { Shell } from "./shell";
import { SignIn } from "./sign-in";
import { Banner } from "./ui";
import { Workshop } from "./workshop";

type View = "workshop" | "add";

const rejected = "The printer could not be reached. Nothing was saved.";
const lost = "The connection was lost. Check the printer list before trying again.";

export function App() {
  if (window.location.pathname === "/login") return <SignIn />;
  if (window.location.pathname === "/settings") {
    return (
      <Shell current="Settings">
        <Settings />
      </Shell>
    );
  }
  return <WorkshopScreen />;
}

function WorkshopScreen() {
  const openedFailed = new URLSearchParams(window.location.search).has("failed");
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [notice, setNotice] = useState<string | null>(openedFailed ? rejected : null);
  const [view, setView] = useState<View>(openedFailed ? "add" : "workshop");
  const [query, setQuery] = useState("");
  const [hideOffline, setHideOffline] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stop = false;
    async function load() {
      try {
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
      } catch {
        if (!stop) setError("The printer list could not be read.");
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
        setNotice(rejected);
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
    <Shell current="Printers">
      {error ? <Banner>{error}</Banner> : null}
      {view === "add" ? (
        <AddPrinter notice={notice} onCancel={() => setView("workshop")} onSubmit={connect} />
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
    </Shell>
  );
}
