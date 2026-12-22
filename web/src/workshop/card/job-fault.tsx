import type { ReactNode } from "react";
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
  offerRecovery?: boolean | undefined;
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

function RecoverableFault({ printer, state, error, announcement }: Props) {
  const code = pausedPrintError(state, error?.code);
  const recovery = useRecovery(printer, code);
  const message = recoveryMessage(recovery.view);
  return (
    <>
      <RecoveryPlacement error={error} code={code} recovery={recovery}>
        {message ? <RecoveryStatus recovery={recovery} /> : null}
      </RecoveryPlacement>
      <JobAnnouncement>{message ? statusAnnouncement(message, recovery) : announcement}</JobAnnouncement>
    </>
  );
}

function pausedPrintError(state: Reach, code?: string) {
  return state === "paused" && isPrintError(code) ? code : undefined;
}

/** The primary error owns matching controls. A result can outlast that error and stays in the job. */
function RecoveryPlacement({
  error,
  code,
  recovery,
  children: status,
}: {
  error: PrinterError | null;
  code?: string | undefined;
  recovery: ReturnType<typeof useRecovery>;
  children: ReactNode;
}) {
  const { view } = recovery;
  const inline = !!error && "code" in view && view.code === code;
  return (
    <>
      {error ? <ErrorPanel error={error}>{inline ? (offeredChoice(recovery) ?? status) : null}</ErrorPanel> : null}
      {inline ? null : status}
    </>
  );
}

function offeredChoice({ view, submit, unread }: ReturnType<typeof useRecovery>) {
  if (view.state !== "offered" || unread) return null;
  return <RecoveryChoice key={view.offer} offer={view} submit={submit} />;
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
