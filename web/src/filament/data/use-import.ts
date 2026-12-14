import { useEffect, useRef, useState } from "react";
import {
  type Draft,
  draftOf,
  type ImportSource,
  importBody,
  importSpools,
  type Preview,
  previewImport,
} from "./import";
import type { Changed } from "./spool-changes";

/** The chosen file: its name and its text, sent again on Import. */
export type PickedFile = { name: string; text: string };

/** A preview, with the source and file text it is of and the choices made on it. */
type Loaded = { source: ImportSource; text: string; preview: Preview; draft: Draft };

type State = {
  source: ImportSource | null;
  file: PickedFile | null;
  loaded: Loaded | null;
  /** The service's words for a file it could not read, or for an import it refused. */
  error: string | null;
  busy: boolean;
};

const nothing: State = { source: null, file: null, loaded: null, error: null, busy: false };

/** `current` with the service's answer to its preview. */
function previewed(current: State, answer: Changed<Preview>, source: ImportSource, text: string): State {
  if (!answer.ok) return { ...current, error: answer.error, busy: false };
  const loaded = { source, text, preview: answer.value, draft: draftOf(answer.value) };
  return { ...current, loaded, busy: false };
}

const shown = (loaded: Loaded | null) =>
  loaded ? { preview: loaded.preview, draft: loaded.draft } : { preview: null, draft: null };

/**
 * The import's file, its preview and the person's choices, kept across the four steps. A new
 * file or source asks for a new preview, which starts the choices again from its presets; an
 * answer about an earlier file or source is ignored.
 */
export function useImport() {
  const [state, setState] = useState<State>(nothing);
  /** Counts the files and sources chosen, so only the latest one's answers count. */
  const turn = useRef(0);
  /** Counts the files chosen, so only the latest one read is used. */
  const reads = useRef(0);
  const chosen = useRef<Pick<State, "source" | "file">>(nothing);
  /** Leaving the screen ends the flow: an answer that arrives later is ignored. */
  useEffect(
    () => () => {
      turn.current++;
    },
    [],
  );

  async function pick(source: ImportSource | null, file: PickedFile | null) {
    const mine = ++turn.current;
    chosen.current = { source, file };
    const ready = source !== null && file !== null;
    setState({ ...nothing, source, file, busy: ready });
    if (!ready) return;
    const answer = await previewImport(source, file.text);
    if (mine === turn.current) setState((current) => previewed(current, answer, source, file.text));
  }

  const chooseSource = (source: ImportSource) => pick(source, chosen.current.file);

  /** Reads `file`, then previews it with the source chosen by then, unless another file was chosen. */
  async function chooseFile(file: File) {
    const mine = ++reads.current;
    const text = await file.text().catch(() => null);
    if (mine !== reads.current) return;
    if (text === null) return unreadable();
    await pick(chosen.current.source, { name: file.name, text });
  }

  /** A file that could not be read leaves no file chosen, so another can be. */
  function unreadable() {
    turn.current++;
    chosen.current = { source: chosen.current.source, file: null };
    setState({ ...nothing, source: chosen.current.source, error: "The file could not be read." });
  }

  const change = (next: Partial<Draft>) =>
    setState((current) =>
      current.loaded
        ? { ...current, loaded: { ...current.loaded, draft: { ...current.loaded.draft, ...next } } }
        : current,
    );

  /** Imports with the choices made; answers whether it was done for the file still chosen. */
  async function commit(): Promise<boolean> {
    const { loaded } = state;
    if (!loaded) return false;
    const mine = turn.current;
    setState((current) => ({ ...current, error: null, busy: true }));
    const answer = await importSpools(importBody(loaded.source, loaded.text, loaded.preview, loaded.draft));
    if (mine !== turn.current) return false;
    setState((current) => ({ ...current, error: answer.ok ? null : answer.error, busy: false }));
    return answer.ok;
  }

  const { source, file, error, busy } = state;
  return { source, file, error, busy, ...shown(state.loaded), chooseSource, chooseFile, change, commit };
}
