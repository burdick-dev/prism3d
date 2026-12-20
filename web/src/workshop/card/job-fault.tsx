import type { PrinterError } from "../data/errors";
import type { Printer, Reach } from "../data/printers";
import { isPrintError } from "../data/recovery";
import { useRecovery } from "../data/use-recovery";
import { ErrorPanel } from "./error-panel";
import { RecoveryChoice, RecoveryStatus, recoveryMessage } from "./recovery";

type Props = {
  printer: Printer;
  state: Reach;
  error: PrinterError | null;
  announcement: string | null;
  offerRecovery?: boolean;
};

export function JobFault(props: Props) {
  if (props.offerRecovery && props.printer.model.protocol === "bambu") return <RecoverableFault {...props} />;
  return (
    <>
      {props.error ? <ErrorPanel error={props.error} /> : null}
      <JobAnnouncement>{props.announcement}</JobAnnouncement>
    </>
  );
}

/** Use the primary job error as the sole home for an exact matching offer, never a slot/HMS notice. */
function RecoverableFault({ printer, state, error, announcement }: Props) {
  const code = state === "paused" && isPrintError(error?.code) ? error?.code : undefined;
  const recovery = useRecovery(printer, code);
  const { view } = recovery;
  const matches = "code" in view && view.code === code;
  const message = recoveryMessage(view);
  const status = message ? <RecoveryStatus recovery={recovery} /> : null;
  return (
    <>
      {error ? (
        <ErrorPanel error={error}>
          {matches && view.state === "offered" && !recovery.unread ? (
            <RecoveryChoice key={view.offer} offer={view} submit={recovery.submit} />
          ) : null}
          {matches ? status : null}
        </ErrorPanel>
      ) : null}
      {matches ? null : status}
      <JobAnnouncement>{message ? statusAnnouncement(message, recovery) : announcement}</JobAnnouncement>
    </>
  );
}

function statusAnnouncement(message: string, { checking, unread }: ReturnType<typeof useRecovery>) {
  if (checking) return "Checking printer status…";
  return unread ? `Printer status could not be read. ${message}` : message;
}

function JobAnnouncement({ children }: { children: string | null }) {
  return (
    <p className="visually-hidden" role="status">
      {children}
    </p>
  );
}
