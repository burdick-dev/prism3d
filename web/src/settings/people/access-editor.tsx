import { useEffect, useState } from "react";
import { useStandaloneFilament } from "../../filament/host";
import { Banner, Button, Select } from "../../ui";
import { signInToSettings } from "../paths";
import type { Person } from "./people";

type Printer = { id: string; name: string };
type Role = "admin" | "member" | "suspended";
type Props = { person: Person; own: boolean; onChanged: (notice?: string) => Promise<void> };

export function AccessEditor(props: Props) {
  const [open, setOpen] = useState(false);
  return open ? (
    <Edit {...props} close={() => setOpen(false)} />
  ) : (
    <Button type="button" variant="secondary" onClick={() => setOpen(true)}>
      Change access for {props.person.name}
    </Button>
  );
}

function Edit({ person, own, onChanged, close }: Props & { close: () => void }) {
  const standalone = useStandaloneFilament();
  const [role, setRole] = useState<Role>(person.suspended ? "suspended" : person.workshop_role);
  // The identity API requires explicit Member scope. Null grants all printers, even future ones.
  const [ids, setIds] = useState<string[] | null>(standalone ? [] : person.printer_ids);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function save() {
    setBusy(true);
    const body = { role, version: person.access_version, printer_ids: role === "member" ? ids : undefined };
    const response = await fetch(`/api/people/${person.id}/access`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }).catch(() => null);
    if (response?.status === 204 && own) return signInToSettings();
    if (response?.status === 401) return signInToSettings();
    if (response?.status === 204) {
      await onChanged();
      close();
      return;
    }
    if (response?.status === 409) {
      const conflict = await response.json().catch(() => null);
      // A new version remounts the editor. Keep the explanation on the roster.
      await onChanged(conflict?.error ?? "Access changed. Review the latest settings.");
    } else {
      setError("Could not confirm access. Reload to check what was saved.");
    }
    setBusy(false);
  }
  return (
    <fieldset disabled={busy} className="access-editor">
      <legend>Access for {person.name}</legend>
      <Select
        label={standalone ? "Filament role" : "Workshop role"}
        value={role}
        onChange={(e) => setRole(e.target.value as Role)}
      >
        <option value="member">Member</option>
        <option value="admin">Admin</option>
        <option value="suspended">Suspended</option>
      </Select>
      <RoleScope role={role} ids={ids} change={setIds} />
      <p>Saving signs {own ? "you" : person.name} out and revokes outstanding codes.</p>
      {error && <Banner>{error}</Banner>}
      <div className="row-actions">
        <Button type="button" variant="secondary" onClick={close}>
          Cancel
        </Button>
        <Button type="button" onClick={save}>
          {busy ? "Saving…" : "Save access"}
        </Button>
      </div>
    </fieldset>
  );
}

type ScopeProps = { ids: string[] | null; change: (ids: string[] | null) => void };

function RoleScope({ role, ...scope }: ScopeProps & { role: Role }) {
  const standalone = useStandaloneFilament();
  if (role === "suspended") return <p>Cannot sign in until access is restored.</p>;
  if (role === "member") return standalone ? null : <PrinterScope {...scope} />;
  return (
    <p>{standalone ? "Can manage people and settings." : "Can manage people, equipment and all local printers."}</p>
  );
}

function useLocalPrinters() {
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const controller = new AbortController();
    fetch("/api/printers", { signal: controller.signal, cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) throw new Error();
        const data = await response.json();
        if (!Array.isArray(data)) throw new Error();
        setPrinters(data);
      })
      .catch(() => {
        if (!controller.signal.aborted) setFailed(true);
      });
    return () => controller.abort();
  }, []);
  return { printers, failed };
}

function PrinterScope({ ids, change }: ScopeProps) {
  const { printers, failed } = useLocalPrinters();
  return (
    <>
      <label>
        <input type="checkbox" checked={ids === null} onChange={(e) => change(e.target.checked ? null : [])} /> All
        local printers, including future printers
      </label>
      {ids !== null && (
        <>
          {!ids.length && <p>No printers selected. This Member can monitor printers but cannot operate them.</p>}
          {failed ? (
            <Banner>Could not load printers. Reopen to try again.</Banner>
          ) : (
            printers?.map(({ id, name }) => (
              <label key={id}>
                <input
                  type="checkbox"
                  checked={ids.includes(id)}
                  onChange={(e) => change(e.target.checked ? [...ids, id] : ids.filter((value) => value !== id))}
                />{" "}
                {name}
              </label>
            ))
          )}
        </>
      )}
    </>
  );
}
