import { useRef, useState } from "react";
import {
  type Draft,
  draftOf,
  type ImportSource,
  importBody,
  importSpools,
  type Preview,
  previewImport,
} from "./import";

/** The chosen file: its name and its text, sent again on Import. */
export type PickedFile = { name: string; text: string };

type State = {
  source: ImportSource | null;
  file: PickedFile | null;
  preview: Preview | null;
  draft: Draft | null;
  /** The service's words for a file it could not read, or for an import it refused. */
  error: string | null;
  busy: boolean;
};

const nothing: State = { source: null, file: null, preview: null, draft: null, error: null, busy: false };

/**
 * The import's file, its preview and the person's choices, kept across the four steps. A new
 * file or source asks for a new preview, which starts the choices again from its presets.
 */
export function useImport() {
  const [state, setState] = useState<State>(nothing);
  const turn = useRef(0);

  async function pick(source: ImportSource | null, file: PickedFile | null) {
    const mine = ++turn.current;
    const ready = source !== null && file !== null;
    setState({ ...nothing, source, file, busy: ready });
    if (!ready) return;
    const answer = await previewImport(source, file.text);
    if (mine !== turn.current) return;
    setState((current) =>
      answer.ok
        ? { ...current, preview: answer.value, draft: draftOf(answer.value), busy: false }
        : { ...current, error: answer.error, busy: false },
    );
  }

  const change = (next: Partial<Draft>) =>
    setState((current) => (current.draft ? { ...current, draft: { ...current.draft, ...next } } : current));

  /** Imports with the choices made; answers whether it was done. */
  async function commit(): Promise<boolean> {
    const { source, file, preview, draft } = state;
    if (!source || !file || !preview || !draft) return false;
    setState((current) => ({ ...current, error: null, busy: true }));
    const answer = await importSpools(importBody(source, file.text, preview, draft));
    setState((current) => ({ ...current, error: answer.ok ? null : answer.error, busy: false }));
    return answer.ok;
  }

  return { ...state, pick, change, commit };
}
