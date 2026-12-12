import { type ReactNode, useEffect, useEffectEvent, useId, useRef } from "react";
import "../../confirm-dialog.css";
import "./add-sensor.css";

export function SensorDialog({
  heading,
  busy,
  onCancel,
  fallbackFocus,
  children,
}: {
  heading: string;
  busy: boolean;
  onCancel: () => void;
  fallbackFocus?: () => HTMLElement | null;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const getFallback = useEffectEvent(() => fallbackFocus?.());

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      if (opener?.isConnected && opener !== document.body) {
        opener.focus();
        if (document.activeElement === opener) return;
      }
      const fallback = getFallback();
      if (fallback?.isConnected) fallback.focus();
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
