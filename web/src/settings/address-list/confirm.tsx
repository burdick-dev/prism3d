import type { ReactNode } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { useWrite } from "../people/state";

/** Asks before an address list changes, such as an entry being removed, and closes once `act` says it is done. */
export function ConfirmChange({
  title,
  confirm,
  busyConfirm = "Removing…",
  notice,
  busy,
  write,
  act,
  onClose,
  children,
}: {
  title: string;
  confirm: string;
  busyConfirm?: string;
  notice: string | null;
  busy: boolean;
  write: ReturnType<typeof useWrite>["write"];
  act: () => Promise<boolean>;
  onClose: () => void;
  /** What the change does. */
  children: ReactNode;
}) {
  return (
    <ConfirmDialog
      title={title}
      confirm={confirm}
      busyConfirm={busyConfirm}
      notice={notice}
      busy={busy}
      onConfirm={() =>
        void write(async () => {
          if (await act()) onClose();
        })
      }
      onCancel={() => {
        if (!busy) onClose();
      }}
    >
      {children}
    </ConfirmDialog>
  );
}
