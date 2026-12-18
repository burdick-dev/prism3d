import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { AddForm } from "../address-list/form";
import { add, remove, type Screen } from "../address-list/requests";
import { Copyable } from "../api-clients/shown";
import { useWrite } from "../people/state";
import { empty, hint, type Proxies, proxies, proxyLine, type TrustedProxy } from "./proxies";
import { useProxiesScreen } from "./state";
import "../api-clients/api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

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
      <RemoveDialog
        proxy={removing}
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
        <div className="providers">
          {read.proxies.map((proxy) => (
            <article key={proxy.id} className="provider">
              <div>
                <p className="provider-name">{proxy.name}</p>
                <p className="client-scopes">{proxy.network}</p>
                <p>{proxyLine(proxy)}</p>
              </div>
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                aria-label={`Remove ${proxy.name}`}
                onClick={() => onRemove(proxy)}
              >
                Remove
              </Button>
            </article>
          ))}
        </div>
      ) : (
        <p className="hint">{empty}</p>
      )}
    </>
  );
}

function RemoveDialog({
  proxy,
  notice,
  busy,
  write,
  screen,
  onClose,
}: {
  proxy: TrustedProxy | null;
  notice: string | null;
  busy: boolean;
  write: Write;
  screen: Screen<Proxies>;
  onClose: () => void;
}) {
  if (!proxy) return null;
  return (
    <ConfirmDialog
      title={`Stop trusting ${proxy.name}?`}
      confirm="Stop trusting"
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onConfirm={() =>
        void write(async () => {
          if (await remove(proxies, proxy.id, screen)) onClose();
        })
      }
      onCancel={() => {
        if (!busy) onClose();
      }}
    >
      Requests through {proxy.network} are taken to come from it from now on. Devices behind it lose access to the
      Spoolman-compatible API unless {proxy.network} is on its allowlist, which it should not be.
    </ConfirmDialog>
  );
}
