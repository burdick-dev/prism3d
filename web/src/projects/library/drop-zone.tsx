import { DropZone as AnyDropZone } from "../../drop-zone";
import { fileProblem } from "../data/import-file";

/** The 3MF import's drop zone: one downloaded .3mf, once a location is chosen. */
export function DropZone({
  destination,
  onSelect,
  rejection,
}: {
  destination?: string;
  onSelect: (file: File) => void;
  rejection?: string;
}) {
  return (
    <AnyDropZone
      label="3MF file"
      accept=".3mf"
      prompt={destination ? "Drop your downloaded 3MF here" : "Choose an available location before importing"}
      detail="One .3mf file · Up to 64 MiB"
      release={["Release to import", destination ?? ""]}
      disabled={!destination}
      check={fileProblem}
      onSelect={onSelect}
      rejection={rejection}
    />
  );
}
