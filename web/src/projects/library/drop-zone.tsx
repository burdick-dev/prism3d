import { type ChangeEvent, type DragEvent, useId, useRef, useState } from "react";
import { Banner, Button } from "../../ui";
import { fileProblem } from "../data/import-file";

export function DropZone({ onSelect, rejection }: { onSelect: (file: File) => void; rejection?: string }) {
  const input = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [over, setOver] = useState(false);
  const [error, setError] = useState(rejection ?? null);
  const [instruction, detail] = over
    ? ["Release to import", "Workshop Library"]
    : ["Drop your downloaded 3MF here", "One .3mf file · Up to 64 MiB"];

  function select(files: FileList, hasFolder = false) {
    const problem = fileProblem(files, hasFolder);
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

  return (
    <>
      <fieldset
        className="import-drop-zone"
        aria-label="3MF file"
        data-over={over}
        onDragEnter={() => setOver(true)}
        onDragOver={(event) => event.preventDefault()}
        onDragLeave={leave}
        onDrop={drop}
      >
        <strong>{instruction}</strong>
        <span id={hint}>{detail}</span>
        <input hidden ref={input} type="file" accept=".3mf" aria-label="Choose file" onChange={choose} />
        <Button type="button" aria-describedby={hint} onClick={() => input.current?.click()}>
          Choose file
        </Button>
      </fieldset>
      {error ? <Banner>{error}</Banner> : null}
    </>
  );
}
