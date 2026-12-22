import { useReducer, useState } from "react";
import type { CameraConfig } from "../data/camera";
import type { Camera, Printer } from "../data/printers";
import type { CameraTarget } from "./camera-test";

export type CameraProps = {
  saved?: Camera | null | undefined;
  printer?: Printer | undefined;
  builtIn?: boolean;
  required?: boolean;
  changed?: boolean;
  onEdit?: () => void;
};

function addressType(value: string) {
  if (!value.trim()) return null;
  return /^https?:\/\//i.test(value.trim()) ? "http" : "other";
}

/** Even edits within the same scheme invalidate a test. Only the form holds the address. */
export function useCameraAddress() {
  const [revision, edited] = useReducer((n) => n + 1, 0);
  const [address, setAddress] = useState<ReturnType<typeof addressType>>(null);
  function enter(value: string) {
    const next = addressType(value);
    edited();
    setAddress(next);
    return next;
  }
  return { revision, address, enter };
}

/** Keep the saved format separate from the replacement's default. */
export function useCameraFormat({ saved, printer, builtIn, onEdit }: CameraProps) {
  const config = printer?.camera_config;
  const { address, enter, revision } = useCameraAddress();
  const [override, setOverride] = useState<CameraConfig["kind"]>();
  const [savedKind] = useState(config?.kind ?? "auto");
  const initial = address ? "auto" : savedKind;
  const kind = override ?? initial;
  const showFormat = (address ?? addressType(saved?.shown ?? "")) === "http";

  function change(value: string) {
    if (enter(value) !== address) setOverride(undefined);
    onEdit?.();
  }

  function select(kind: string) {
    setOverride(kind as CameraConfig["kind"]);
    onEdit?.();
  }

  function target(): CameraTarget | undefined {
    if (address) return { source: "url", camera_kind: kind };
    if (!printer) return;
    const printer_id = printer.id;
    if (saved) return { source: "saved", printer_id, camera_kind: kind !== initial ? kind : undefined };
    if (builtIn) return { source: "builtin", printer_id };
    return undefined;
  }

  // The saved URL's path and query can be secret. Use the server's inference.
  function snapshotsOnly() {
    if (address || kind !== "auto") return kind === "snapshot";
    return initial === "auto" ? saved?.kind === "snapshot" : config?.auto_snapshot === true;
  }

  return {
    replacing: !!address,
    kind,
    initial,
    showFormat,
    change,
    select,
    jpeg: snapshotsOnly(),
    key: `${revision}:${kind}:${saved?.revision}:${printer?.connection_revision}`,
    target: target(),
  };
}
