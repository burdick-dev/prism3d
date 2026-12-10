import "./plate-image.css";
import { useEffect, useRef, useState } from "react";

/**
 * The slicer's plate image beside the job's name (Figma, Event workflows), so what is printing
 * shows at a glance. Pressing it opens a larger view. Its address carries the image's own key, so
 * it never shows a later job's image.
 */
export function PlateImage({ printerId, image, name }: { printerId: string; image: string; name: string }) {
  const [open, setOpen] = useState(false);
  const src = `/api/printers/${encodeURIComponent(printerId)}/plate-image?image=${encodeURIComponent(image)}`;
  return (
    <>
      <button
        type="button"
        className="plate-image"
        aria-label={`Plate image for ${name}, larger`}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <img src={src} alt="" />
      </button>
      {open ? <PlateView src={src} name={name} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

/** The plate image, larger, in a modal dialog: Escape, Close, or the backdrop closes it. */
function PlateView({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: a click on the backdrop closes; Escape closes through onCancel.
    <dialog
      ref={dialog}
      className="dialog plate-view"
      aria-label={`Plate image for ${name}`}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => event.target === event.currentTarget && onClose()}
    >
      <img src={src} alt={`${name} on the plate, as the slicer drew it`} />
      <button type="button" onClick={onClose}>
        Close
      </button>
    </dialog>
  );
}
