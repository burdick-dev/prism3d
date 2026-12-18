import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { AddForm } from "../address-list/form";
import { Copyable } from "../api-clients/shown";
import { useWrite } from "../people/state";
import { type Address, addressLine, empty, hint, serverAddress } from "./addresses";
import { add, remove, type Screen } from "./requests";
import { useAddressesScreen } from "./state";
import "../api-clients/api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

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
      <RemoveDialog
        address={removing}
        notice={notice}
        busy={busy}
        write={write}
        screen={screen}
        onClose={() => {
          setRemoving(null);
          setNotice(null);
        }}
      />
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
      <div className="providers">
        {addresses.map((address) => (
          <article key={address.id} className="provider">
            <div>
              <p className="provider-name">{address.name}</p>
              <p className="client-scopes">{address.network}</p>
              <p>{addressLine(address)}</p>
            </div>
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              aria-label={`Remove ${address.name}`}
              onClick={() => onRemove(address)}
            >
              Remove
            </Button>
          </article>
        ))}
      </div>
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

function RemoveDialog({
  address,
  notice,
  busy,
  write,
  screen,
  onClose,
}: {
  address: Address | null;
  notice: string | null;
  busy: boolean;
  write: Write;
  screen: Screen;
  onClose: () => void;
}) {
  if (!address) return null;
  return (
    <ConfirmDialog
      title={`Remove ${address.name}?`}
      confirm="Remove"
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onConfirm={() =>
        void write(async () => {
          if (await remove(address.id, screen)) onClose();
        })
      }
      onCancel={() => {
        if (!busy) onClose();
      }}
    >
      Requests from {address.network} are refused from now on. If Moonraker runs there, it stops reporting the filament
      it uses until the address is added again.
    </ConfirmDialog>
  );
}
