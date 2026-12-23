import type { ReadValue } from "@prism3d/shared/runtime";
import { readValue } from "../data/query";
import type { Changed } from "../data/spool-changes";

/** Preserve a refusal's explanation while letting the runtime keep the previous successful read. */
export class ReadRefused extends Error {}

export function answer<T>(result: Changed<T>): T {
  if (result.ok) return result.value;
  throw new ReadRefused(result.error);
}

export function editorRead<T>(snapshot: ReadValue<T> | undefined) {
  const state = readValue(snapshot);
  if (snapshot?.status === "failed" && snapshot.error instanceof ReadRefused) {
    return { value: state.value, error: snapshot.error.message };
  }
  return state;
}
