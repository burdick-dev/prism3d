import { type ReactNode, useEffect, useReducer } from "react";
import { Button } from "../ui";
import "./saved-connection.css";

export type SavedConnectionStatus = {
  state: "unchecked" | "checking" | "connected" | "not_connected" | "disconnected";
  checked_at?: string | null;
  disconnected_at?: string | null;
  reason?: string | null;
};

type SummaryProps = {
  status: SavedConnectionStatus;
  statusId?: string | undefined;
  testing?: boolean;
  busy?: boolean;
  showBolt?: boolean | undefined;
  identity?: ReactNode;
  details?: ReactNode;
  notice?: ReactNode;
  onTest: () => void;
  onEdit: () => void;
  onRemove?: (() => void) | undefined;
  removeLabel?: string;
};

const regularActions = { test: "Test connection", edit: "secondary", needsAttention: false } as const;
const needsEdit = { ...regularActions, edit: "primary", needsAttention: true } as const;
const statusViews = {
  unchecked: { label: "Connection saved", ...regularActions },
  checking: { label: "Checking…", ...regularActions },
  connected: { label: "Connected", ...regularActions },
  not_connected: { label: "Not connected", ...needsEdit },
  disconnected: { label: "Disconnected", ...needsEdit, test: "Try now" },
};

const checking: SavedConnectionStatus = { state: "checking" };

export function ConnectionSummary({
  status,
  statusId,
  testing,
  busy,
  showBolt,
  identity,
  details,
  notice,
  onTest,
  onEdit,
  onRemove,
  removeLabel = "Remove connection",
}: SummaryProps) {
  const shown = testing ? checking : status;
  const view = statusViews[shown.state];
  const disabled = Boolean(testing || busy);
  return (
    <div className="saved-connection">
      <ConnectionReport status={shown} statusId={statusId} showBolt={showBolt} identity={identity} details={details} />
      {notice}
      <div className="saved-connection-actions">
        <Button type="button" variant="secondary" disabled={disabled} onClick={onTest}>
          {view.test}
        </Button>
        <Button type="button" variant={view.edit} disabled={disabled} onClick={onEdit}>
          Edit connection
        </Button>
      </div>
      {onRemove ? (
        <button type="button" className="saved-connection-link" disabled={disabled} onClick={onRemove}>
          {removeLabel}
        </button>
      ) : null}
    </div>
  );
}

function ConnectionReport({
  status,
  statusId,
  showBolt,
  identity,
  details,
}: Pick<SummaryProps, "status" | "statusId" | "showBolt" | "identity" | "details">) {
  const { state } = status;
  const { needsAttention } = statusViews[state];
  const diagnostics = needsAttention ? details : null;
  return (
    <div className="saved-connection-summary">
      <div className="saved-connection-status" id={statusId} role="status" data-state={state}>
        <span className="saved-connection-label">Status</span>
        <ConnectionState status={status} showBolt={showBolt} />
        {needsAttention ? <ConnectionProblem status={status} retrying={state === "disconnected"} /> : null}
      </div>
      {identity ? <div className="saved-connection-details">{identity}</div> : null}
      {diagnostics ? <div className="saved-connection-details">{diagnostics}</div> : null}
    </div>
  );
}

export function ConnectionState({
  status,
  showBolt,
  automatic,
}: Pick<SummaryProps, "status" | "showBolt"> & { automatic?: boolean }) {
  const { state } = status;
  const { label, needsAttention } = statusViews[state];
  const connected = state === "connected";
  return (
    <div className={`saved-connection-state ${state}`}>
      {!automatic && (needsAttention || connected) ? (
        <ConnectionIndicator bolt={showBolt} cut={needsAttention} />
      ) : null}
      <strong>{automatic && state === "disconnected" ? "Disconnected · retrying" : label}</strong>
      {connected ? (
        <span className="saved-connection-time">
          <StatusTime at={status.checked_at} checked />
        </span>
      ) : null}
    </div>
  );
}

function ConnectionProblem({ status, retrying }: { status: SavedConnectionStatus; retrying: boolean }) {
  const reason = status.reason ?? (retrying ? "The connection stopped answering" : "Check the saved connection.");
  return (
    <p className="saved-connection-problem">
      <span>{reason}</span>
      {retrying ? (
        <>
          <StatusTime at={status.disconnected_at} separator=" " />
          {" · Trying again"}
        </>
      ) : (
        <StatusTime at={status.checked_at} checked separator=" · " />
      )}
    </p>
  );
}

function StatusTime({
  at,
  checked,
  separator,
}: {
  at?: string | null | undefined;
  checked?: boolean;
  separator?: string;
}) {
  const timestamp = at ? Date.parse(at) : NaN;
  const [, refresh] = useReducer((tick: number) => tick + 1, 0);
  useEffect(() => {
    if (!Number.isFinite(timestamp)) return;

    // Align updates to the timestamp rather than to when Settings opened.
    function schedule() {
      const elapsed = Math.max(0, Date.now() - timestamp);
      const untilNextMinute = minuteMs - (elapsed % minuteMs);
      return setTimeout(() => {
        refresh();
        timer = schedule();
      }, untilNextMinute);
    }
    let timer = schedule();
    return () => clearTimeout(timer);
  }, [timestamp]);

  if (!at || !Number.isFinite(timestamp)) return null;
  return (
    <>
      {separator}
      <time dateTime={at}>
        {checked ? "Checked " : null}
        {relativeTime(timestamp)}
      </time>
    </>
  );
}

const minuteMs = 60_000;
const relative = new Intl.RelativeTimeFormat("en", { numeric: "always", style: "short" });

function relativeTime(timestamp: number) {
  const minutes = Math.max(0, Math.floor((Date.now() - timestamp) / minuteMs));
  if (minutes === 0) return "just now";
  if (minutes < 60) return relative.format(-minutes, "minute");
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return relative.format(-hours, "hour");
  return relative.format(-Math.floor(hours / 24), "day");
}

function ConnectionIndicator({ bolt, cut }: { bolt?: boolean | undefined; cut: boolean }) {
  if (!bolt) return <span className="saved-connection-dot" aria-hidden="true" />;
  return (
    <svg aria-hidden="true" viewBox="0 0 16 16" width="16" height="16">
      <path fill="currentColor" d="M9.6 1 3 9h4l-.6 6 6.6-8h-4L9.6 1Z" />
      {cut ? <path stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" d="m2 2 12 12" /> : null}
    </svg>
  );
}

export function SavedSecret({
  kind,
  replacing,
  disabled,
  onToggle,
}: {
  kind: "token" | "key";
  replacing: boolean;
  disabled?: boolean;
  onToggle: () => void;
}) {
  return (
    <div className="saved-connection-secret">
      {replacing ? null : <span>Saved {kind} will be kept</span>}
      <button type="button" className="saved-connection-link" disabled={disabled} onClick={onToggle}>
        {replacing ? `Keep saved ${kind}` : `Replace ${kind}`}
      </button>
    </div>
  );
}
