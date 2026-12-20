import { useRef } from "react";
import { Banner, Button } from "../../ui";
import { signInToSettings } from "../paths";
import { SettingsDialog } from "../settings-dialog";
import type { Accounts, Connection } from "./api";
import { Connect, Manage, Remove, statusLabel } from "./prusa-panels";
import { type Prusa, type PrusaReturn, usePrusa } from "./use-prusa";

export function PrusaAccounts({ callback }: { callback: PrusaReturn }) {
  const state = usePrusa("general", callback);
  const { accounts, panel } = state;
  const title = useRef<HTMLElement>(null);
  if (state.guest) return <SignInFirst />;
  if (!accounts) return <Loading state={state} />;
  return (
    <>
      {!panel && <Feedback state={state} />}
      <Connections state={state} accounts={accounts} title={title} />
      {panel && <AccountDialog state={state} panel={panel} fallbackFocus={() => title.current} />}
    </>
  );
}

export function Feedback({ state: { notice, error } }: { state: Prusa }) {
  if (error) return <Banner>{error}</Banner>;
  return notice ? <p role="status">{notice}</p> : null;
}

type ConnectionList = { state: Prusa; accounts: Accounts; title: React.RefObject<HTMLElement | null> };

function Connections({ state: { show }, accounts, title }: ConnectionList) {
  const another = accounts.connections.length > 0;
  const name = another && accounts.enabled ? "Another Prusa account" : "Prusa account";
  return (
    <>
      {accounts.connections.map((account) => (
        <fieldset key={account.id} className="connection-row" aria-label={account.name}>
          <div>
            <strong>{account.name}</strong>
            <p>Prusa account · {statusLabel[account.status]}</p>
          </div>
          <Button type="button" variant="secondary" onClick={() => show({ mode: "manage", account })}>
            Manage
          </Button>
        </fieldset>
      ))}
      <fieldset className="connection-row" aria-label={name}>
        <div>
          <strong ref={title} tabIndex={-1}>
            {name}
          </strong>
          <p>{setup(accounts.enabled, another)}</p>
        </div>
        {accounts.enabled && (
          <Button type="button" variant="secondary" onClick={() => show({ mode: "connect" })}>
            Connect
          </Button>
        )}
      </fieldset>
    </>
  );
}

type DialogProps = { state: Prusa; panel: NonNullable<Prusa["panel"]>; fallbackFocus: () => HTMLElement | null };

function AccountDialog({ state, panel, fallbackFocus }: DialogProps) {
  return (
    <SettingsDialog
      className="provider-dialog"
      heading={panelTitle(panel.mode, panel.account)}
      busy={!!state.busy}
      onCancel={() => state.show()}
      fallbackFocus={fallbackFocus}
    >
      {panel.mode === "manage" && <Manage state={state} account={panel.account} />}
      {panel.mode === "remove" && <Remove state={state} account={panel.account} />}
      {panel.mode === "connect" && <Connect state={state} account={panel.account} />}
      <Feedback state={state} />
    </SettingsDialog>
  );
}

export const setupRequired =
  "Setup required on the workshop server. Enable Prusa sign-in and configure the settings key.";

function setup(enabled: boolean, another: boolean) {
  if (!enabled) return setupRequired;
  return another ? "Add a different Prusa account under its own name" : "Not connected";
}

function panelTitle(mode: string, account?: Connection) {
  if (mode === "remove") return `Remove ${account?.name}?`;
  if (mode === "connect") return "Prusa account";
  return account?.name ?? "Prusa account";
}

export function Loading({ state: { error, start } }: { state: Prusa }) {
  if (!error) return <p role="status">Loading Prusa accounts…</p>;
  return (
    <div className="connection-row">
      <Banner>{error}</Banner>
      <Button type="button" variant="secondary" onClick={() => start({ action: "load" })}>
        Retry
      </Button>
    </div>
  );
}

function SignInFirst() {
  return (
    <fieldset className="connection-row community-account" aria-label="Prusa account">
      <div>
        <strong>Prusa account</strong>
        <p>Sign in to Prism3D first. A connected account belongs to one profile, even in an open workshop.</p>
        <p>Local printers, public search and manual imports still work without signing in.</p>
      </div>
      <Button type="button" variant="secondary" onClick={signInToSettings}>
        Sign in to Prism3D
      </Button>
    </fieldset>
  );
}
