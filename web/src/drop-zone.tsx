import { type ChangeEvent, type DragEvent, type MouseEvent, type ReactNode, useId, useRef, useState } from "react";
import { Banner, Button } from "./ui";
import "./drop-zone.css";

type Selection =
  | { multiple?: false; onSelect: (file: File) => void }
  | { multiple: true; onSelect: (files: File[]) => void };

/** Both input methods use the same checks. Copy a multi-selection before clearing the input. */
export function DropZone({
  label,
  accept,
  prompt,
  detail,
  release,
  art,
  disabled = false,
  check,
  multiple,
  onSelect,
  buttonLabel = multiple ? "Choose files" : "Choose file",
  rejection,
}: Selection & {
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
  /** Why the files are refused: the words to show, or the words with a code naming the problem. */
  check: (files: ArrayLike<File>, hasFolder: boolean) => string | { code: string; message: string } | null;
  buttonLabel?: string;
  rejection?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [over, setOver] = useState(false);
  const [error, setError] = useState<{ code?: string; message: string } | null>(
    rejection ? { message: rejection } : null,
  );
  const [instruction, shown] = over ? release : [prompt, detail];

  function select(files: FileList, hasFolder = false) {
    if (disabled) return;
    const problem = check(files, hasFolder);
    setError(typeof problem === "string" ? { message: problem } : problem);
    if (problem) return;
    if (multiple) onSelect(Array.from(files));
    else if (files[0]) onSelect(files[0]);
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
          multiple={multiple}
          aria-label={buttonLabel}
          onChange={choose}
        />
        <Button type="button" disabled={disabled} aria-describedby={hint} onClick={() => input.current?.click()}>
          {buttonLabel}
        </Button>
      </fieldset>
      {error ? <Banner code={error.code}>{error.message}</Banner> : null}
    </>
  );
}
