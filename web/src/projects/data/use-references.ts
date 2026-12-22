import { keepPreviousData, skipToken, useQuery } from "@tanstack/react-query";
import { createContext, useContext, useId } from "react";
import type { ReturnPoint } from "../location";
import { getSnapshotChoices, resolveReference } from "./design-references";
import type { Design, LibraryTarget } from "./designs";
import { getProjectFiles, revisionChoices } from "./file-api";
import { getLibrary, LibraryReadError } from "./library-api";

export const ReferenceVisit = createContext<{ check: number; point?: ReturnPoint | undefined }>({ check: 0 });

// A bookmark carries IDs, not permission. Never seed this visit from a previous
// Library read. A profile recheck also invalidates the current reference.
function useFresh<T>(key: unknown[], load: ((signal: AbortSignal) => Promise<T>) | null, preserveForm = false) {
  const { check } = useContext(ReferenceVisit);
  const visit = useId();
  return useQuery({
    queryKey: ["design-reference", visit, check, ...key],
    queryFn: load ? ({ signal }) => load(signal) : skipToken,
    gcTime: 0,
    ...(preserveForm ? { placeholderData: keepPreviousData } : {}),
    networkMode: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

export function useReference(target: Design["target"], preserveForm = false) {
  const read = (link: LibraryTarget) => (signal: AbortSignal) => resolveReference(link, signal);
  const load = target && "project_id" in target ? read(target) : null;
  return useFresh([target], load, preserveForm);
}

export function useReferenceProjects() {
  return useFresh(["projects"], getLibrary);
}

export const kinds = { project: "Project", model: "Model", revision: "File revision", snapshot: "Snapshot" } as const;
export type Kind = keyof typeof kinds;

async function choices(projectId: string, kind: Kind, signal: AbortSignal) {
  if (kind === "snapshot") {
    const snapshots = await getSnapshotChoices(projectId, signal);
    return snapshots.map(({ id, name }) => ({ id, label: name }));
  }
  const history = await getProjectFiles(projectId, signal);
  if (kind === "model") return (history.models ?? []).map(({ id, name }) => ({ id, label: name }));
  return revisionChoices(history);
}

export function useReferenceChoices(projectId: string, kind?: Kind) {
  return useFresh([projectId, kind], kind ? (signal) => choices(projectId, kind, signal) : null);
}

export function denied(error: unknown) {
  return error instanceof LibraryReadError && [401, 403, 404].includes(error.status);
}
