import { useState } from "react";
import { Banner, Button } from "../../ui";
import { ConfirmChange } from "../address-list/confirm";
import { Entries } from "../address-list/entries";
import { AddForm } from "../address-list/form";
import { add, remove, type Screen } from "../address-list/requests";
import { Copyable } from "../api-clients/shown";
import { useWrite } from "../people/state";
import {
  empty,
  hint,
  type Proxies,
  type ProxyRow,
  proxies,
  proxyLine,
  proxyRows,
  serveDetail,
  servesTrusted,
} from "./proxies";
import { trustTailscaleServe } from "./requests";
import { useProxiesScreen } from "./state";
import "../api-clients/api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

/** What the section is asking about: removing a row, or trusting Tailscale serve. */
type Asking = { removing: ProxyRow } | { serve: true };

/**
 * The proxies whose forwarding is believed (ADR 0025), so the Spoolman-compatible API's allowlist and
 * the API clients' last address see the device behind them rather than the proxy.
 */
export function TrustedProxies() {
  const { hidden, read, error, notice, setNotice, screen } = useProxiesScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const [asking, setAsking] = useState<Asking | null>(null);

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
      {notice && !asking ? <Banner>{notice}</Banner> : null}
      <Listing read={read} busy={busy} onRemove={(row) => setAsking({ removing: row })} />
      {read ? (
        <Adding read={read} busy={busy} write={write} screen={screen} onTrustServe={() => setAsking({ serve: true })} />
      ) : null}
      {asking ? (
        <Asked
          asking={asking}
          seenFrom={read?.seen_from ?? null}
          notice={notice}
          busy={busy}
          write={write}
          screen={screen}
          onClose={() => {
            setAsking(null);
            setNotice(null);
          }}
        />
      ) : null}
    </section>
  );
}

/** The add form while it is open; otherwise the buttons that add a proxy or trust Tailscale serve. */
function Adding({
  read,
  busy,
  write,
  screen,
  onTrustServe,
}: {
  read: Proxies;
  busy: boolean;
  write: Write;
  screen: Screen<Proxies>;
  onTrustServe: () => void;
}) {
  const [adding, setAdding] = useState(false);
  if (adding) {
    return (
      <AddForm
        hint={hint}
        busy={busy}
        onAdd={(network, name) => write(() => add(proxies, network, name, screen))}
        onCancel={() => setAdding(false)}
      />
    );
  }
  return (
    <div className="actions">
      <Button type="button" disabled={busy} onClick={() => setAdding(true)}>
        Add a proxy
      </Button>
      {servesTrusted(read.proxies) ? null : (
        <Button type="button" variant="secondary" disabled={busy} onClick={onTrustServe}>
          Trust Tailscale serve
        </Button>
      )}
    </div>
  );
}

/** The confirm for what the section is asking about. */
function Asked({
  asking,
  seenFrom,
  screen,
  ...change
}: {
  asking: Asking;
  seenFrom: string | null;
  notice: string | null;
  busy: boolean;
  write: Write;
  screen: Screen<Proxies>;
  onClose: () => void;
}) {
  if ("serve" in asking) {
    return (
      <ConfirmChange
        {...change}
        title="Trust Tailscale serve?"
        confirm="Trust"
        busyConfirm="Trusting…"
        act={() => trustTailscaleServe(screen)}
      >
        {serveDetail(seenFrom)}
      </ConfirmChange>
    );
  }
  const row = asking.removing;
  return (
    <ConfirmChange
      {...change}
      title={`Stop trusting ${row.name}?`}
      confirm="Stop trusting"
      act={() => removeAll(row.ids, screen)}
    >
      Requests through {row.network} are taken to come from it from now on. Devices behind it lose access to the
      Spoolman-compatible API unless they connect to Prism3D another way.
    </ConfirmChange>
  );
}

/** Removes every proxy of a row together. True once all are gone. */
async function removeAll(ids: string[], screen: Screen<Proxies>): Promise<boolean> {
  const gone = await Promise.all(ids.map((id) => remove(proxies, id, screen)));
  return gone.every(Boolean);
}

/** Where this page's request seemed to come from, and the proxies, or why none are needed yet. */
function Listing({ read, busy, onRemove }: { read: Proxies | null; busy: boolean; onRemove: (row: ProxyRow) => void }) {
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
        <Entries entries={proxyRows(read.proxies)} line={proxyLine} busy={busy} onRemove={onRemove} />
      ) : (
        <p className="hint">{empty}</p>
      )}
    </>
  );
}
