import { useState } from "react";
import { Button, Field } from "../../ui";
import { CheckedTime } from "../projects/checked-time";
import type { Connection } from "./api";
import { DiscoverySummary, PrinterReview } from "./printer-results";
import type { Prusa } from "./use-prusa";

export const statusLabel = { connected: "Connected", expired: "Sign-in expired", unavailable: "Unavailable" };
type Saved = { state: Prusa; account: Connection };

function nameTaken(state: Prusa, name: string, account?: Connection) {
  return state.accounts?.connections.some(
    (other) => other.id !== account?.id && other.name.toLowerCase() === name.toLowerCase(),
  );
}

type ConnectProps = { state: Prusa; account?: Connection | undefined };

export function Connect({ state, account }: ConnectProps) {
  return (
    <>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd>
          <Status account={account} />
        </dd>
        <dt>What it allows</dt>
        <dd>Verify your Prusa account and look for printers in Prusa Connect. Nothing is added until you confirm.</dd>
      </dl>
      <p>
        This connection is private to your profile. You’ll sign in on Prusa’s site in this tab. Prism3D never asks for
        your password or codes. Your PrusaLink printers won’t change.
      </p>
      {account && <p>Your current connection stays in place until the new account is verified.</p>}
      <ConnectForm
        state={state}
        account={account}
        onCancel={() => state.show(account && { mode: "manage", account })}
      />
    </>
  );
}

export function ConnectForm({ state, account, onCancel }: ConnectProps & { onCancel: () => void }) {
  const [name, setName] = useState(account?.name ?? "");
  const trimmed = name.trim();
  const duplicate = nameTaken(state, trimmed, account);
  const disabled = !!state.busy || !trimmed || duplicate;
  return (
    <form
      className="discover-settings-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled) state.start({ action: "connect", account, name: trimmed });
      }}
    >
      <Field
        label="Connection name"
        value={name}
        onChange={(event) => setName(event.target.value)}
        placeholder="Home Prusa"
        autoComplete="off"
        required
        maxLength={60}
        disabled={!!state.busy}
        hint={duplicate ? "Choose a different name. You already use this one." : undefined}
      />
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={!!state.busy} onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={disabled}>
          {state.busy
            ? "Opening Prusa…"
            : state.destination === "printers"
              ? "Sign in on Prusa’s site"
              : "Connect on Prusa’s site"}
        </Button>
      </div>
    </form>
  );
}

function Status({ account }: { account?: Connection | undefined }) {
  if (!account) return <span className="check-pending">Not connected</span>;
  return (
    <>
      <span className={account.status === "connected" ? "check-passed" : "check-failed"}>
        {statusLabel[account.status]}
      </span>
      <CheckedTime seconds={Date.parse(account.checked_at) / 1000} />
    </>
  );
}

export function Manage({ state, account }: Saved) {
  const { busy, show, discovery } = state;
  if (discovery && state.reviewing) {
    return <PrinterReview account={account} state={state} result={discovery} onCancel={() => show()} />;
  }
  return (
    <>
      <p>Your connection to a Prusa account, private to your profile.</p>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd>
          <Status account={account} />
        </dd>
        <dt>Provider</dt>
        <dd>Prusa account</dd>
        <dt>Printables</dt>
        <dd>{account.printables_verified ? "Verified" : "Not verified · Printables actions stay off"}</dd>
        <dt>Prusa Connect</dt>
        <dd>{account.prusa_connect_verified ? "Verified" : "Printer access not tested"}</dd>
      </dl>
      {discovery && <DiscoverySummary result={discovery} review={state.review} dismiss={() => show()} />}
      {busy === "printers" && <p role="status">Checking for printers…</p>}
      <div className="discover-settings-actions">
        {state.accounts?.enabled && <VerificationActions state={state} account={account} />}
        <Button type="button" variant="secondary" disabled={!!busy} onClick={() => show()}>
          Close
        </Button>
      </div>
      <Button type="button" className="link" disabled={!!busy} onClick={() => show({ mode: "remove", account })}>
        Remove connection
      </Button>
    </>
  );
}

function VerificationActions({ state, account }: Saved) {
  const { busy, show, start, discovery, retryDiscovery } = state;
  const connected = account.status === "connected";
  const retry = retryDiscovery || discovery?.printers.length === 0;
  return (
    <>
      {connected && (
        <>
          <Button
            type="button"
            variant="secondary"
            disabled={!!busy}
            onClick={() => start({ action: "test", account })}
          >
            {busy === "test" ? "Testing…" : "Test connection"}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={!!busy}
            onClick={() => start({ action: "printers", account })}
          >
            {retry ? "Retry printer check" : "Check for new printers"}
          </Button>
        </>
      )}
      <Button type="button" variant="secondary" disabled={!!busy} onClick={() => show({ mode: "connect", account })}>
        {connected ? "Use a different account" : "Reconnect"}
      </Button>
    </>
  );
}

export function Remove({ state: { busy, start, show }, account }: Saved) {
  return (
    <>
      <p>
        Remove this connection from your profile and cancel any pending replacement? Your other connections and local
        printers won’t change. Revoke Prism3D’s access separately on Prusa’s site.
      </p>
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={!!busy} onClick={() => show({ mode: "manage", account })}>
          Cancel
        </Button>
        <Button
          type="button"
          className="danger"
          disabled={!!busy}
          onClick={() => start({ action: "disconnect", account })}
        >
          {busy ? "Removing…" : "Remove"}
        </Button>
      </div>
    </>
  );
}
