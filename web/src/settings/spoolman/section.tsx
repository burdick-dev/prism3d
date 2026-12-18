import { useState } from "react";
import { Banner, Button } from "../../ui";
import { Entries } from "../address-list/entries";
import { AddForm } from "../address-list/form";
import { RemoveDialog } from "../address-list/remove-dialog";
import { Copyable } from "../api-clients/shown";
import { useWrite } from "../people/state";
import { type Address, addressLine, empty, hint, serverAddress } from "./addresses";
import { add, remove } from "./requests";
import { useAddressesScreen } from "./state";
import "../api-clients/api-clients.css";

/**
 * Who may reach the Spoolman-compatible API (ADR 0014): the addresses listed here, which anyone who
 * can change settings adds and removes. It works whether or not the workshop requires sign-in.
 */
export function SpoolmanAccess() {
  const { hidden, addresses, error, notice, setNotice, screen } = useAddressesScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<Address | null>(null);

  if (hidden) return null;
  return (
    <section className="api-clients spoolman-access">
      <div className="section-head">
        <h2>Spoolman-compatible API</h2>
        <p>
          Moonraker, OctoPrint and Home Assistant can use your spools as if this were a Spoolman server. They can't sign
          in, so only the addresses listed here can reach it, and a browser never can.
        </p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice && !removing ? <Banner>{notice}</Banner> : null}
      <Listing addresses={addresses} busy={busy} onRemove={setRemoving} />
      <Adding
        open={addresses !== null}
        adding={adding}
        setAdding={setAdding}
        busy={busy}
        onAdd={(network, name) => write(() => add(network, name, screen))}
      />
      {removing ? (
        <RemoveDialog
          title={`Remove ${removing.name}?`}
          confirm="Remove"
          notice={notice}
          busy={busy}
          write={write}
          remove={() => remove(removing.id, screen)}
          onClose={() => {
            setRemoving(null);
            setNotice(null);
          }}
        >
          Requests from {removing.network} are refused from now on. If Moonraker runs there, it stops reporting the
          filament it uses until the address is added again.
        </RemoveDialog>
      ) : null}
    </section>
  );
}

/** The server address and the entries, or, before the first, why nothing can reach the API. */
function Listing({
  addresses,
  busy,
  onRemove,
}: {
  addresses: Address[] | null;
  busy: boolean;
  onRemove: (address: Address) => void;
}) {
  const [said, setSaid] = useState("");
  if (!addresses) return null;
  if (!addresses.length) return <p className="hint">{empty}</p>;
  return (
    <>
      <div className="shown-secret">
        <p>Give each program this as its Spoolman server. Moonraker and OctoPrint-Spoolman add /api themselves.</p>
        <Copyable label="Spoolman server" value={serverAddress(window.location.origin)} onCopied={setSaid} />
        <p className="hint" aria-live="polite">
          {said}
        </p>
      </div>
      <Entries entries={addresses} line={addressLine} busy={busy} onRemove={onRemove} />
    </>
  );
}

/** The form while it is open; otherwise the button that opens it. */
function Adding({
  open,
  adding,
  setAdding,
  busy,
  onAdd,
}: {
  /** False until the addresses are read. */
  open: boolean;
  adding: boolean;
  setAdding: (adding: boolean) => void;
  busy: boolean;
  onAdd: (network: string, name: string) => Promise<string | null | undefined>;
}) {
  if (!open) return null;
  if (adding) return <AddForm hint={hint} busy={busy} onAdd={onAdd} onCancel={() => setAdding(false)} />;
  return (
    <div className="actions">
      <Button type="button" disabled={busy} onClick={() => setAdding(true)}>
        Add an address
      </Button>
    </div>
  );
}
