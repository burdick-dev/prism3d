import { type ReactNode, useEffect, useId, useRef } from "react";

/**
 * A spool page dialog (Figma: Edit spool 159:2652, Put on a reusable spool 148:2241; a bottom
 * sheet on a phone, 150:2722). A native modal: focus stays inside, the page behind is inert,
 * Escape closes it, and focus returns to whatever opened it.
 */
export function SpoolDialog({
  title,
  detail,
  className,
  onClose,
  children,
}: {
  title: string;
  detail: string;
  className?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const detailId = useId();
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal?.();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);
  return (
    <dialog
      ref={dialog}
      aria-modal="true"
      aria-labelledby={titleId}
      aria-describedby={detailId}
      className={["dialog", "spool-dialog", className].filter(Boolean).join(" ")}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <div className="spool-dialog-body">
        <span className="sheet-handle" aria-hidden="true" />
        <div className="spool-dialog-title">
          <h2 id={titleId}>{title}</h2>
          <p id={detailId}>{detail}</p>
        </div>
        {children}
      </div>
    </dialog>
  );
}
