import { type ChangeEvent, type DragEvent, type MouseEvent, type ReactNode, useId, useRef, useState } from "react";
import { Banner, Button } from "./ui";
import "./drop-zone.css";

/**
 * One file, dropped or chosen (Projects' 3MF import, the filament app's Add from invoice). The
 * whole zone and its button open the picker. `check` says what is wrong with what was dropped or
 * chosen, in words to show, or null for a file to take.
 */
export function DropZone({
  label,
  accept,
  prompt,
  detail,
  release,
  art,
  disabled = false,
  check,
  onSelect,
  rejection,
}: {
  /** The zone's name for assistive technology, such as "3MF file". */
  label: string;
  /** The picker's file types, such as ".3mf". */
  accept: string;
  prompt: string;
  detail: string;
  /** What the zone says while a file is held over it, and its detail then. */
  release: [string, string];
  art?: ReactNode;
  disabled?: boolean;
  check: (files: ArrayLike<File>, hasFolder: boolean) => string | null;
  onSelect: (file: File) => void;
  rejection?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [over, setOver] = useState(false);
  const [error, setError] = useState(rejection ?? null);
  const [instruction, shown] = over ? release : [prompt, detail];

  function select(files: FileList, hasFolder = false) {
    if (disabled) return;
    const problem = check(files, hasFolder);
    setError(problem);
    if (!problem) onSelect(files[0]);
  }

  function choose({ currentTarget }: ChangeEvent<HTMLInputElement>) {
    if (currentTarget.files?.length) select(currentTarget.files);
    currentTarget.value = "";
  }

  function leave({ relatedTarget, currentTarget }: DragEvent<HTMLFieldSetElement>) {
    if (!(relatedTarget instanceof Node && currentTarget.contains(relatedTarget))) setOver(false);
  }

  function drop(event: DragEvent<HTMLFieldSetElement>) {
    event.preventDefault();
    setOver(false);
    const { files, items } = event.dataTransfer;
    const hasFolder = Array.from(items).some((item) => item.webkitGetAsEntry?.()?.isDirectory);
    select(files, hasFolder);
  }

  /** A click anywhere on the zone opens the picker, except on its own button and input. */
  function open(event: MouseEvent<HTMLFieldSetElement>) {
    if (!disabled && !(event.target as Element).closest("button, input")) input.current?.click();
  }

  return (
    <>
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: the button inside opens the same picker from the keyboard. */}
      <fieldset
        className="drop-zone"
        aria-label={label}
        disabled={disabled}
        data-over={over}
        onClick={open}
        onDragEnter={() => setOver(!disabled)}
        onDragOver={(event) => event.preventDefault()}
        onDragLeave={leave}
        onDrop={drop}
      >
        {art}
        <strong>{instruction}</strong>
        <span id={hint}>{shown}</span>
        <input
          hidden
          disabled={disabled}
          ref={input}
          type="file"
          accept={accept}
          aria-label="Choose file"
          onChange={choose}
        />
        <Button type="button" disabled={disabled} aria-describedby={hint} onClick={() => input.current?.click()}>
          Choose file
        </Button>
      </fieldset>
      {error ? <Banner>{error}</Banner> : null}
    </>
  );
}
