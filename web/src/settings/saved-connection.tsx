import type { ReactNode } from "react";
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
  statusId?: string;
  testing?: boolean;
  busy?: boolean;
  showBolt?: boolean;
  identity?: ReactNode;
  details?: ReactNode;
  notice?: ReactNode;
  onTest: () => void;
  onEdit: () => void;
  onRemove?: () => void;
  removeLabel?: string;
};

const statusLabels = {
  unchecked: "Connection saved",
  checking: "Checking…",
  connected: "Connected",
  not_connected: "Not connected",
  disconnected: "Disconnected",
};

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
  const state = testing ? "checking" : status.state;
  const disconnected = state === "disconnected";
  const needsAttention = disconnected || state === "not_connected";
  const disabled = Boolean(testing || busy);
  return (
    <div className="saved-connection">
      <div className="saved-connection-summary">
        <div className="saved-connection-status" id={statusId} role="status">
          <span className="saved-connection-label">Status</span>
          <div className={`saved-connection-state ${state}`}>
            {needsAttention || state === "connected" ? (
              <ConnectionIndicator bolt={showBolt} cut={needsAttention} />
            ) : null}
            <strong>{statusLabels[state]}</strong>
            <span className="saved-connection-time">
              {state === "connected" ? <CheckTime at={status.checked_at} /> : null}
            </span>
          </div>
          {needsAttention ? <ConnectionProblem status={status} retrying={disconnected} /> : null}
        </div>
        {identity ? <div className="saved-connection-details">{identity}</div> : null}
        {needsAttention && details ? <div className="saved-connection-details">{details}</div> : null}
      </div>
      {notice}
      <div className="saved-connection-actions">
        <Button type="button" variant="secondary" disabled={disabled} onClick={onTest}>
          {disconnected ? "Try now" : "Test connection"}
        </Button>
        <Button type="button" variant={needsAttention ? "primary" : "secondary"} disabled={disabled} onClick={onEdit}>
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

function ConnectionProblem({ status, retrying }: { status: SavedConnectionStatus; retrying: boolean }) {
  const since = relativeTime(status.disconnected_at);
  const reason = status.reason ?? (retrying ? "The connection stopped answering" : "Check the saved connection.");
  return (
    <p className="saved-connection-problem">
      {reason}
      {retrying ? (
        <>
          {since ? (
            <>
              {" "}
              <time dateTime={status.disconnected_at ?? undefined}>{since}</time>
            </>
          ) : null}
          {" · Trying again"}
        </>
      ) : (
        <CheckTime at={status.checked_at} separator />
      )}
    </p>
  );
}

function CheckTime({ at, separator = false }: { at?: string | null; separator?: boolean }) {
  const age = relativeTime(at);
  if (!age || !at) return null;
  return (
    <>
      {separator ? " · " : null}
      <time dateTime={at}>Checked {age}</time>
    </>
  );
}

const relative = new Intl.RelativeTimeFormat("en", { numeric: "always", style: "short" });

function relativeTime(at?: string | null) {
  if (!at) return undefined;
  const timestamp = Date.parse(at);
  if (!Number.isFinite(timestamp)) return undefined;
  const minutes = Math.max(0, Math.floor((Date.now() - timestamp) / 60_000));
  if (minutes === 0) return "just now";
  if (minutes < 60) return relative.format(-minutes, "minute");
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return relative.format(-hours, "hour");
  return relative.format(-Math.floor(hours / 24), "day");
}

function ConnectionIndicator({ bolt, cut }: { bolt?: boolean; cut: boolean }) {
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
