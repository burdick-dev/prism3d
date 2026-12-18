import { useState } from "react";
import { Banner, Button } from "../../ui";
import { Entries } from "../address-list/entries";
import { AddForm } from "../address-list/form";
import { RemoveDialog } from "../address-list/remove-dialog";
import { add, remove } from "../address-list/requests";
import { Copyable } from "../api-clients/shown";
import { useWrite } from "../people/state";
import { empty, hint, type Proxies, proxies, proxyLine, type TrustedProxy } from "./proxies";
import { useProxiesScreen } from "./state";
import "../api-clients/api-clients.css";

/**
 * The proxies whose forwarding is believed (ADR 0025), so the Spoolman-compatible API's allowlist and
 * the API clients' last address see the device behind them rather than the proxy.
 */
export function TrustedProxies() {
  const { hidden, read, error, notice, setNotice, screen } = useProxiesScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<TrustedProxy | null>(null);

  if (hidden) return null;
  return (
    <section className="api-clients trusted-proxies">
      <div className="section-head">
        <h2>Trusted proxies</h2>
        <p>
          When another proxy sits in front of this one, every request seems to come from it. Trust it here and requests
          to the Spoolman-compatible and filament APIs are followed back to the device that sent them.
        </p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice && !removing ? <Banner>{notice}</Banner> : null}
      <Listing read={read} busy={busy} onRemove={setRemoving} />
      {read ? (
        adding ? (
          <AddForm
            hint={hint}
            busy={busy}
            onAdd={(network, name) => write(() => add(proxies, network, name, screen))}
            onCancel={() => setAdding(false)}
          />
        ) : (
          <div className="actions">
            <Button type="button" disabled={busy} onClick={() => setAdding(true)}>
              Add a proxy
            </Button>
          </div>
        )
      ) : null}
      {removing ? (
        <RemoveDialog
          title={`Stop trusting ${removing.name}?`}
          confirm="Stop trusting"
          notice={notice}
          busy={busy}
          write={write}
          remove={() => remove(proxies, removing.id, screen)}
          onClose={() => {
            setRemoving(null);
            setNotice(null);
          }}
        >
          Requests through {removing.network} are taken to come from it from now on. Devices behind it lose access to
          the Spoolman-compatible API unless {removing.network} is on its allowlist, which it should not be.
        </RemoveDialog>
      ) : null}
    </section>
  );
}

/** Where this page's request seemed to come from, and the proxies, or why none are needed yet. */
function Listing({
  read,
  busy,
  onRemove,
}: {
  read: Proxies | null;
  busy: boolean;
  onRemove: (proxy: TrustedProxy) => void;
}) {
  const [said, setSaid] = useState("");
  if (!read) return null;
  return (
    <>
      {read.seen_from ? (
        <div className="shown-secret">
          <p>
            This request came from {read.seen_from}. If that is a proxy rather than your computer, it is the address to
            trust.
          </p>
          <Copyable label="Address seen" value={read.seen_from} onCopied={setSaid} />
          <p className="hint" aria-live="polite">
            {said}
          </p>
        </div>
      ) : null}
      {read.proxies.length ? (
        <Entries entries={read.proxies} line={proxyLine} busy={busy} onRemove={onRemove} />
      ) : (
        <p className="hint">{empty}</p>
      )}
    </>
  );
}
