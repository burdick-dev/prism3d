import type { ReactNode } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { useWrite } from "../people/state";

/** Asks before an address list's entry is removed, and closes once `remove` says it is gone. */
export function RemoveDialog({
  title,
  confirm,
  notice,
  busy,
  write,
  remove,
  onClose,
  children,
}: {
  title: string;
  confirm: string;
  notice: string | null;
  busy: boolean;
  write: ReturnType<typeof useWrite>["write"];
  remove: () => Promise<boolean>;
  onClose: () => void;
  /** What removing the entry changes. */
  children: ReactNode;
}) {
  return (
    <ConfirmDialog
      title={title}
      confirm={confirm}
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onConfirm={() =>
        void write(async () => {
          if (await remove()) onClose();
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
