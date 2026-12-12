import { type ReactNode, useEffect, useId, useRef } from "react";
import "../../confirm-dialog.css";
import "./add-sensor.css";

export function SensorDialog({
  heading,
  busy,
  onCancel,
  children,
}: {
  heading: string;
  busy: boolean;
  onCancel: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const titleId = useId();

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);

  useEffect(() => {
    title.current?.focus();
  }, [heading]);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      className="dialog ha-device-dialog"
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onCancel();
      }}
    >
      <div className="dialog-body">
        <h2 id={titleId} ref={title} tabIndex={-1}>
          {heading}
        </h2>
        {children}
      </div>
    </dialog>
  );
}
