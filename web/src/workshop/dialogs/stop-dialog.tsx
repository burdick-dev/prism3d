import { ConfirmDialog } from "../../confirm-dialog";
import { jobTitle, type Printer } from "../data/printers";

export function StopDialog({
  printer,
  notice,
  busy = false,
  onCancel,
  onConfirm,
}: {
  printer: Printer;
  notice: string | null;
  busy?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <ConfirmDialog
      title={`Stop the print on ${printer.name}?`}
      confirm="Stop print"
      busyConfirm="Stopping…"
      cancel="Keep printing"
      notice={notice}
      busy={busy}
      onCancel={onCancel}
      onConfirm={onConfirm}
    >
      {jobTitle(printer)} stops now and cannot be resumed. The part stays on the bed.
    </ConfirmDialog>
  );
}
