import { useEffect, useState } from "react";
import {
  fleetCounts,
  jobTitle,
  progressPercent,
  reach,
  visiblePrinters,
  type Printer,
} from "./printers";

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

  async function connect(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const response = await fetch("/api/printers", {
      method: "POST",
      body: form,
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

  const counts = fleetCounts(printers ?? []);
  const shown = visiblePrinters(printers ?? [], query, hideOffline);

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <span className="mark" aria-hidden="true" />
          <span>Prism3D</span>
        </div>
        <nav>
          <a className="current" href="/">
            Printers
          </a>
          <span>Filament</span>
          <span>Projects</span>
          <span>Settings</span>
        </nav>
      </aside>
      <main>
        {error ? <p className="banner">{error}</p> : null}
        {view === "add" ? (
          <AddPrinter failed={failed} onCancel={() => setView("workshop")} onSubmit={connect} />
        ) : (
          <Workshop
            printers={printers}
            shown={shown}
            counts={counts}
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
      </main>
    </div>
  );
}

function Workshop({
  printers,
  shown,
  counts,
  query,
  hideOffline,
  onQuery,
  onHideOffline,
  onAdd,
}: {
  printers: Printer[] | null;
  shown: Printer[];
  counts: { printing: number; idle: number; offline: number };
  query: string;
  hideOffline: boolean;
  onQuery: (value: string) => void;
  onHideOffline: (value: boolean) => void;
  onAdd: () => void;
}) {
  return (
    <>
      <header className="heading">
        <div>
          <h1>Printers</h1>
          <p>A live view of the machines in your workshop.</p>
        </div>
        <button type="button" onClick={onAdd}>
          Add printer
        </button>
      </header>
      <section className="counts" aria-label="Fleet">
        <Count label="Printing" value={counts.printing} />
        <Count label="Idle" value={counts.idle} />
        <Count label="Offline" value={counts.offline} />
      </section>
      <div className="tools">
        <input
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          placeholder="Find a printer"
          aria-label="Find a printer"
        />
        <label className="toggle">
          <input
            type="checkbox"
            checked={hideOffline}
            onChange={(event) => onHideOffline(event.target.checked)}
          />
          Hide offline
        </label>
      </div>
      {printers === null ? (
        <p className="quiet">Loading printers.</p>
      ) : shown.length === 0 ? (
        <section className="empty">
          <h2>{printers.length === 0 ? "No printers yet" : "No matching printers"}</h2>
          <p>
            {printers.length === 0
              ? "Add a Moonraker printer to see its job and temperatures."
              : "Try another name, or show the offline printers."}
          </p>
          {printers.length === 0 ? (
            <button type="button" onClick={onAdd}>
              Add printer
            </button>
          ) : null}
        </section>
      ) : (
        <section className="cards">
          {shown.map((printer) => (
            <PrinterCard key={printer.id} printer={printer} />
          ))}
        </section>
      )}
    </>
  );
}

function Count({ label, value }: { label: string; value: number }) {
  return (
    <div>
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function PrinterCard({ printer }: { printer: Printer }) {
  const state = reach(printer);
  const progress = progressPercent(printer);
  const temps = printer.nozzle_temp != null || printer.bed_temp != null;
  return (
    <article className="card">
      <header>
        <span className="machine" aria-hidden="true" />
        <div>
          <h2>{printer.name}</h2>
          <p>{printer.address}</p>
        </div>
        <em className={state}>{labelFor(state)}</em>
      </header>
      <section>
        <h3>Job</h3>
        <p className="job">{jobTitle(printer)}</p>
        {progress != null ? (
          <div className="progress" aria-label={`${progress} percent`}>
            <span style={{ width: `${progress}%` }} />
            <strong>{progress}%</strong>
          </div>
        ) : null}
      </section>
      {temps ? (
        <section className="temps">
          <h3>Temperatures</h3>
          {printer.nozzle_temp != null ? <Reading label="Nozzle" value={printer.nozzle_temp} /> : null}
          {printer.bed_temp != null ? <Reading label="Bed" value={printer.bed_temp} /> : null}
        </section>
      ) : null}
      <div className="actions">
        <button type="button" disabled>
          Pause
        </button>
        <button type="button" disabled>
          Stop
        </button>
      </div>
    </article>
  );
}

function Reading({ label, value }: { label: string; value: number }) {
  return (
    <p>
      <span>{label}</span>
      <strong>{Math.round(value)}°</strong>
    </p>
  );
}

function labelFor(state: ReturnType<typeof reach>) {
  switch (state) {
    case "printing":
      return "Printing";
    case "paused":
      return "Paused";
    case "finished":
      return "Finished";
    case "failed":
      return "Failed";
    case "offline":
      return "Offline";
    default:
      return "Idle";
  }
}

function AddPrinter({
  failed,
  onCancel,
  onSubmit,
}: {
  failed: boolean;
  onCancel: () => void;
  onSubmit: (event: React.FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <section className="add">
      <header className="heading">
        <div>
          <h1>Add printer</h1>
          <p>Connect a Moonraker printer. It is saved only if the printer accepts the address and token.</p>
        </div>
      </header>
      <form onSubmit={onSubmit}>
        <label>
          Name
          <input name="name" required placeholder="U1" />
        </label>
        <label>
          Address
          <input name="address" required placeholder="printer.local" />
        </label>
        <label>
          Token
          <input name="token" required type="password" autoComplete="off" />
        </label>
        {failed ? <p className="banner">The printer could not be reached. Nothing was saved.</p> : null}
        <div className="actions">
          <button type="button" className="secondary" onClick={onCancel}>
            Cancel
          </button>
          <button type="submit">Connect</button>
        </div>
      </form>
    </section>
  );
}
