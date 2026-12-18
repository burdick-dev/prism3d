import { type ChangeEvent, type DragEvent, useId, useRef, useState } from "react";
import { Banner, Button } from "../../ui";
import { fileProblem } from "../data/import-file";

export function DropZone({
  destination,
  onSelect,
  rejection,
}: {
  destination?: string;
  onSelect: (file: File) => void;
  rejection?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [over, setOver] = useState(false);
  const [error, setError] = useState(rejection ?? null);
  const prompt = destination ? "Drop your downloaded 3MF here" : "Choose an available location before importing";
  const [instruction, detail] = over ? ["Release to import", destination] : [prompt, "One .3mf file · Up to 64 MiB"];

  function select(files: FileList, hasFolder = false) {
    if (!destination) return;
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
        disabled={!destination}
        data-over={over}
        onDragEnter={() => setOver(!!destination)}
        onDragOver={(event) => event.preventDefault()}
        onDragLeave={leave}
        onDrop={drop}
      >
        <strong>{instruction}</strong>
        <span id={hint}>{detail}</span>
        <input
          hidden
          disabled={!destination}
          ref={input}
          type="file"
          accept=".3mf"
          aria-label="Choose file"
          onChange={choose}
        />
        <Button type="button" disabled={!destination} aria-describedby={hint} onClick={() => input.current?.click()}>
          Choose file
        </Button>
      </fieldset>
      {error ? <Banner>{error}</Banner> : null}
    </>
  );
}
