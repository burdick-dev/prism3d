import { ConfirmDialog } from "../../confirm-dialog";
import type { Printer } from "../data/printers";

export function RemoveDialog({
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
      title={`Remove ${printer.name}?`}
      confirm="Remove printer"
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onCancel={onCancel}
      onConfirm={onConfirm}
    >
      Prism3D stops watching this printer and forgets its address and API key. Nothing on the printer changes, and you
      can add it again later.
      {printer.model.protocol === "prusalink" &&
        " This removes PrusaLink for the workshop. Personal Prusa Connect printers and private cameras are kept."}
    </ConfirmDialog>
  );
}
