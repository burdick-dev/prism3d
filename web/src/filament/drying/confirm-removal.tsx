import type { ReactNode } from "react";
import { Banner } from "../../ui";
import type { useDryerChange } from "../data/automatic-drying";
import { SpoolDialog } from "../spool-page/dialog";

type Props = {
  action: string;
  detail: string;
  change: ReturnType<typeof useDryerChange>;
  cancel: () => void;
  confirm: () => void;
  children: ReactNode;
  failed?: boolean;
};

export function ConfirmRemoval({ action, detail, change, cancel, confirm, children, failed }: Props) {
  return (
    <SpoolDialog title={`${action}?`} detail={detail} className="automatic" onClose={change.close}>
      <p>{children}</p>
      {failed ? (
        <Banner code="out_of_date">Session details may be out of date. Close and reopen to try again.</Banner>
      ) : (
        change.error && <Banner code={change.code}>{change.error}</Banner>
      )}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={change.busy} onClick={cancel}>
          Cancel
        </button>
        <button type="button" className="pill secondary danger" disabled={failed || change.blocked} onClick={confirm}>
          {action}
        </button>
      </div>
    </SpoolDialog>
  );
}
