import { useEffect, useLayoutEffect, useRef } from "react";
import type { Accounts, Connection, LocalTarget } from "../../settings/connected-accounts/api";
import { PrinterReview } from "../../settings/connected-accounts/printer-results";
import { Feedback, Loading } from "../../settings/connected-accounts/prusa";
import { ConnectForm, statusLabel } from "../../settings/connected-accounts/prusa-panels";
import { useAccountVisit } from "../../settings/connected-accounts/use-account-visit";
import { type Prusa, usePrusa } from "../../settings/connected-accounts/use-prusa";
import { loginPath } from "../../sign-in/flow";
import { Button, PageHeader } from "../../ui";

type Props = { onCancel: () => void; localTarget?: LocalTarget | undefined };
type Flow = Props & { state: Prusa };

export function AddPrusa({ onCancel, localTarget }: Props) {
  const visit = useAccountVisit();
  return visit === null ? null : (
    <PersonalPrusa key={`${visit}:${localTarget?.id}`} onCancel={onCancel} localTarget={localTarget} />
  );
}

function PersonalPrusa({ onCancel, localTarget }: Props) {
  const state = usePrusa("printers");
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  // The account hook has captured the return. Refresh and Back must not replay it.
  useLayoutEffect(() => {
    const url = new URL(window.location.href);
    url.searchParams.delete("prusa");
    url.searchParams.delete("prusa_id");
    if (url.href !== window.location.href) window.history.replaceState(window.history.state, "", url);
  }, []);
  return (
    <>
      <PageHeader
        title="Printers"
        detail="A live view of the machines in your workshop."
        action={
          <Button type="button" className="link" disabled={state.busy === "enroll"} onClick={onCancel}>
            ‹ Fleet
          </Button>
        }
      />
      <section className="prusa-panel prusa-flow">
        <h2 ref={heading} tabIndex={-1}>
          {localTarget ? `Link Prusa Connect to ${localTarget.name}` : "Prusa · Prusa Connect"}
        </h2>
        {state.accounts && <Feedback state={state} />}
        <AccountStep state={state} onCancel={onCancel} localTarget={localTarget} />
      </section>
    </>
  );
}

function AccountStep({ state, onCancel, localTarget }: Flow) {
  const { accounts, panel } = state;
  if (accounts?.enabled) {
    if (panel?.mode === "manage") {
      return <DiscoveryStep state={state} account={panel.account} onCancel={onCancel} localTarget={localTarget} />;
    }
    if (!accounts.connections.length || panel?.mode === "connect") {
      const cancel = accounts.connections.length ? () => state.show() : onCancel;
      return <SignIn state={state} account={panel?.account} onCancel={cancel} />;
    }
    return <ChooseConnection state={state} accounts={accounts} onCancel={onCancel} />;
  }
  return (
    <>
      {state.guest ? (
        <p>
          <a href={loginPath("/")}>Sign in to Prism3D</a> first. A Prusa connection belongs to one profile, even in an
          open workshop.
        </p>
      ) : accounts ? (
        <p>{accounts.unavailable}</p>
      ) : (
        <Loading state={state} />
      )}
      <div className="prusa-actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </>
  );
}

function SignIn({ state, account, onCancel }: Flow & { account?: Connection | undefined }) {
  return (
    <>
      <p>Sign in on Prusa’s site. Prism3D then finds the printers on your account for you to review.</p>
      <div className="prusa-row">
        <span>
          Your connection<small>{account?.name ?? "New Prusa account"}</small>
        </span>
      </div>
      <p>
        This connection is private to your profile. Nobody else in the workshop can see it or use it. Prism3D never asks
        for your password or codes. Your PrusaLink printers won’t change.
      </p>
      <ConnectForm state={state} account={account} onCancel={onCancel} />
    </>
  );
}

function ChooseConnection({ state, accounts, onCancel }: Flow & { accounts: Accounts }) {
  function choose(account: Connection) {
    if (account.status === "connected") state.start({ action: "printers", account });
    else state.show({ mode: "connect", account });
  }
  return (
    <>
      <p>Choose which of your connections to look for printers on. No extra key is needed.</p>
      {accounts.connections.map((account) => (
        <Button type="button" key={account.id} className="prusa-row" onClick={() => choose(account)}>
          <span>
            {account.name}
            <small>
              Prusa account · {statusLabel[account.status]}
              {account.status !== "connected" && " · Reconnect"}
            </small>
          </span>
        </Button>
      ))}
      <Button type="button" className="prusa-row" onClick={() => state.show({ mode: "connect" })}>
        <span>
          Connect another Prusa account<small>Sign in on Prusa’s site and give the connection its own name</small>
        </span>
      </Button>
      <p>Prism3D looks for printers on the connection you choose. None is added until you confirm.</p>
      <div className="prusa-actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </>
  );
}

function DiscoveryStep(props: Flow & { account: Connection }) {
  const { state, account } = props;
  const { discovery, busy } = state;
  if (discovery?.printers.length) {
    return <PrinterReview {...props} result={discovery} />;
  }
  return (
    <>
      {busy && <p role="status">Checking for printers on {account.name}…</p>}
      {discovery && <p role="status">No printers found on {account.name}.</p>}
      <div className="prusa-actions">
        <Button type="button" variant="secondary" onClick={() => state.show()}>
          Back
        </Button>
        {!busy && (
          <Button type="button" onClick={() => state.start({ action: "printers", account })}>
            Retry printer check
          </Button>
        )}
      </div>
    </>
  );
}
