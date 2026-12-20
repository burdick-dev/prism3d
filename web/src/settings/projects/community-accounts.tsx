import { useEffect, useId, useRef } from "react";
import { Banner, Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { SettingsDialog } from "../settings-dialog";
import { CheckedTime } from "./checked-time";
import { type CommunityAccount, canManage } from "./community-account-api";
import { type AccountState, loadProblem, revocation } from "./use-community-account";
import "./providers.css";

const statusLabels = {
  connected: "Connected",
  expired: "Sign-in expired",
  not_connected: "Not connected",
};
const statusClasses = { connected: "check-passed", expired: "check-failed", not_connected: "check-pending" };

function useConsentReturnFocus(ready: boolean) {
  const title = useRef<HTMLElement>(null);
  useEffect(() => {
    // The cards above us may still be loading when the browser first resolves the callback fragment.
    if (!ready || window.location.hash !== "#community-accounts") return;
    title.current?.focus();
    title.current?.scrollIntoView({ block: "center" });
  }, [ready]);
  return title;
}

export function CommunityAccounts({ state, ready }: { state: AccountState; ready: boolean }) {
  const heading = useId();
  const title = useConsentReturnFocus(ready);
  const { query } = state;
  return (
    <section id="community-accounts" className="settings-card connection-list" aria-labelledby={heading}>
      <div className="settings-heading-row">
        <h3 id={heading}>Community accounts</h3>
        <ScopeBadge scope="Your profile" />
      </div>
      <p className="quiet">
        These accounts are optional and separate from search providers. Public search, model details, Open on site and
        manual import work without an account.
      </p>
      <fieldset className="connection-row community-account" aria-label="MyMiniFactory">
        <div>
          <strong ref={title} tabIndex={-1}>
            MyMiniFactory
          </strong>
          <AccountSummary state={state} />
        </div>
        <AccountControls state={state} />
      </fieldset>
      {state.dialog && query.data && (
        <AccountDialog state={state} account={query.data} action={state.dialog} fallbackFocus={() => title.current} />
      )}
      <UnavailableAccount name="Bambu Cloud (MakerWorld)" />
      <UnavailableAccount name="Printables (Prusa account)" />
      <UnavailableAccount name="Thingiverse" />
      <UnavailableAccount name="Snapmaker Space" note="Use your Snapmaker account on the site." />
    </section>
  );
}

function UnavailableAccount({ name, note }: { name: string; note?: string }) {
  return (
    <div className="connection-row">
      <div>
        <strong>{name}</strong>
        <p>Not available yet{note && ` · ${note}`}</p>
      </div>
    </div>
  );
}

function AccountSummary({ state: { query, busy, dialog } }: { state: AccountState }) {
  if (query.isPending) return <p role="status">Loading connection…</p>;
  if (query.isLoadingError) return null;
  return <SavedStatus data={query.data} checking={busy && !dialog} />;
}

function SavedStatus({ data, checking }: { data: CommunityAccount | null; checking: boolean }) {
  if (!canManage(data)) return <p>Not available yet</p>;
  return (
    <>
      <p role="status">{checking ? "Checking…" : <AccountStatus account={data} />}</p>
      <p>{data.enabled ? "Account verification only" : "Account verification is disabled."}</p>
    </>
  );
}

function AccountStatus({ account: { status, checked_at } }: { account: CommunityAccount }) {
  return (
    <>
      <span className={statusClasses[status]}>{statusLabels[status]}</span>
      {checked_at !== null && <CheckedTime seconds={checked_at} />}
    </>
  );
}

function AccountControls({ state }: { state: AccountState }) {
  const { query } = state;
  if (query.isError) return <LoadError query={query} />;
  if (query.isPending) return null;
  return (
    <>
      {canManage(query.data) && <Actions account={query.data} state={state} />}
      <Result notice={state.notice} />
    </>
  );
}

function Result({ notice }: Pick<AccountState, "notice">) {
  if (!notice) return null;
  if (notice.kind === "error") return <Banner>{notice.message}</Banner>;
  return (
    <p role="status" className="quiet">
      {notice.message}
    </p>
  );
}

function LoadError({ query }: Pick<AccountState, "query">) {
  if (!query.error) return null;
  const { message, retry } = loadProblem(query.error);
  return (
    <>
      <Banner>
        {message} {query.data && "The last status may be out of date."}
      </Banner>
      {retry && (
        <Button type="button" variant="secondary" disabled={query.isFetching} onClick={() => void query.refetch()}>
          Retry account status
        </Button>
      )}
    </>
  );
}

type ActionProps = { account: CommunityAccount; state: AccountState };

function Actions({ account: { enabled, status }, state }: ActionProps) {
  const saved = status !== "not_connected";
  return (
    <div className="discover-settings-actions">
      {enabled && <VerificationActions state={state} status={status} />}
      {saved && (
        <Button type="button" className="link" disabled={state.busy} onClick={() => state.setDialog("disconnect")}>
          Disconnect
        </Button>
      )}
    </div>
  );
}

function VerificationActions({
  state: { busy, setDialog, submit },
  status,
}: {
  state: AccountState;
  status: CommunityAccount["status"];
}) {
  return (
    <>
      {status === "connected" && (
        <Button type="button" variant="secondary" disabled={busy} onClick={() => submit("test")}>
          Test connection
        </Button>
      )}
      <Button type="button" variant="secondary" disabled={busy} onClick={() => setDialog("connect")}>
        {status === "not_connected" ? "Connect" : "Reconnect"}
      </Button>
    </>
  );
}

const dialogs = {
  disconnect: { heading: "Disconnect MyMiniFactory?", progress: "Disconnecting…", confirm: "Disconnect" },
  connect: {
    heading: "MyMiniFactory",
    progress: "Waiting for MyMiniFactory sign-in…",
    confirm: "Continue on MyMiniFactory",
  },
};
type DialogProps = ActionProps & { action: keyof typeof dialogs; fallbackFocus: () => HTMLElement | null };

function AccountDialog({ account, state, action, fallbackFocus }: DialogProps) {
  const { busy, setDialog, submit } = state;
  const { heading, progress, confirm } = dialogs[action];
  const removing = action === "disconnect";
  const cancel = () => setDialog(undefined);
  return (
    <SettingsDialog
      className="provider-dialog"
      heading={heading}
      busy={busy}
      onCancel={cancel}
      fallbackFocus={fallbackFocus}
    >
      {removing ? <DisconnectDetails /> : <Consent account={account} />}
      {busy && <p role="status">{progress}</p>}
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        <Button type="button" className={removing ? "danger" : ""} disabled={busy} onClick={() => submit(action)}>
          {confirm}
        </Button>
      </div>
    </SettingsDialog>
  );
}

function Consent({ account }: { account: CommunityAccount }) {
  return (
    <>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd>
          <AccountStatus account={account} />
        </dd>
        <dt>What Prism3D uses</dt>
        <dd>Account verification only</dd>
      </dl>
      <p>MyMiniFactory’s basic permission can let an app read private data and act on your behalf.</p>
      <p>
        This connection doesn’t enable downloads, imports or printer access. Prism3D doesn’t keep MyMiniFactory profile
        data.
      </p>
      <p>Sign in on MyMiniFactory in this tab. MyMiniFactory handles all verification steps, including MFA.</p>
      {account.status === "connected" && <p>Your current connection stays in place until the new one is verified.</p>}
    </>
  );
}

function DisconnectDetails() {
  return (
    <>
      <p>This removes the connection only from your Prism3D profile and stops account verification. {revocation}</p>
      <p>Search providers, communities, imported projects and printers won’t change.</p>
    </>
  );
}
