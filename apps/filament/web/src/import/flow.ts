import type { ReactiveController, ReactiveControllerHost } from "lit";
import {
  type Draft,
  draftOf,
  type ImportSource,
  importBody,
  importSpools,
  type Preview,
  previewImport,
} from "../data/import";

/** The text used for the preview is also the text sent on Import. */
export type PickedFile = { readonly name: string; readonly text: string };
export type Change = (next: Partial<Draft> | ((draft: Draft) => Partial<Draft>)) => void;

type Notice = { readonly code: "file-unreadable" | "preview-failed" | "import-failed"; readonly text: string };

type Review = {
  readonly status: "review";
  readonly source: ImportSource;
  readonly file: PickedFile;
  readonly preview: Preview;
  readonly draft: Draft;
  readonly commit: { status: "idle" | "saving" | "saved" } | { status: "failed"; notice: Notice };
};

type State =
  | {
      readonly status: "picking";
      readonly source: ImportSource | null;
      readonly file: PickedFile | null;
      readonly notice?: Notice;
    }
  | { readonly status: "reading"; readonly source: ImportSource | null; readonly file: File }
  | { readonly status: "previewing"; readonly source: ImportSource; readonly file: PickedFile }
  | Review;

const initial: State = { status: "picking", source: null, file: null };

/** The wizard draft belongs to one element and one verified session. It is not cached as server data. */
export class ImportFlow implements ReactiveController {
  private current: State = initial;
  private request: AbortController | null = null;
  private fileRead: object | null = null;
  // Commits may already have reached the service; only their UI result is discarded on a new turn.
  private turn = 0;

  constructor(
    private readonly host: ReactiveControllerHost,
    private readonly mayImport: () => boolean,
  ) {
    host.addController(this);
  }

  get state() {
    return this.current;
  }

  get file() {
    return this.state.file;
  }

  get source() {
    return this.state.source;
  }

  get notice() {
    const { state } = this;
    if (state.status === "picking") return state.notice;
    if (state.status === "review" && state.commit.status === "failed") return state.commit.notice;
    return undefined;
  }

  hostDisconnected() {
    this.reset();
  }

  reset() {
    this.fileRead = null;
    this.supersede();
    this.show(initial);
  }

  async chooseSource(source: ImportSource) {
    if (!this.mayImport()) return;
    const { state } = this;
    if (state.status === "reading") this.show({ ...state, source });
    else await this.pick(source, state.file);
  }

  async chooseFile(file: File) {
    if (!this.mayImport()) return;
    this.supersede();
    const read = {};
    this.fileRead = read;
    this.show({ status: "reading", source: this.source, file });
    const text = await readText(file);
    if (read !== this.fileRead || !this.mayImport()) return;
    this.fileRead = null;
    if (text !== null) {
      await this.pick(this.source, { name: file.name, text });
    } else {
      this.show({
        status: "picking",
        source: this.source,
        file: null,
        notice: { code: "file-unreadable", text: "The file could not be read." },
      });
    }
  }

  readonly change: Change = (next) => {
    const { state } = this;
    if (state.status === "review" && state.commit.status !== "saved" && this.mayImport()) {
      const patch = typeof next === "function" ? next(state.draft) : next;
      this.show({ ...state, draft: { ...state.draft, ...patch } });
    }
  };

  async commit() {
    const { state } = this;
    if (state.status !== "review" || state.commit.status === "saving" || state.commit.status === "saved") return;
    if (!this.mayImport()) return;
    const mine = this.turn;
    this.show({ ...state, commit: { status: "saving" } });
    const answer = await importSpools(importBody(state.source, state.file.text, state.preview, state.draft)).catch(
      () => ({
        ok: false as const,
        error: "The change could not be saved. Try again.",
      }),
    );
    if (mine !== this.turn || !this.mayImport() || this.state.status !== "review") return;
    this.show({
      ...this.state,
      commit: answer.ok
        ? { status: "saved" }
        : { status: "failed", notice: { code: "import-failed", text: answer.error } },
    });
  }

  private async pick(source: ImportSource | null, file: PickedFile | null) {
    this.supersede();
    if (!source || !file) return this.show({ status: "picking", source, file });
    const request = new AbortController();
    this.request = request;
    this.show({ status: "previewing", source, file });
    const answer = await previewImport(source, file.text, request.signal).catch(() => ({
      ok: false as const,
      error: "The file could not be previewed. Try again.",
    }));
    if (this.request !== request || !this.mayImport()) return;
    this.request = null;
    if (answer.ok) {
      const preview = answer.value;
      this.show({ status: "review", source, file, preview, draft: draftOf(preview), commit: { status: "idle" } });
    } else {
      this.show({
        status: "picking",
        source,
        file,
        notice: { code: "preview-failed", text: answer.error },
      });
    }
  }

  private supersede() {
    this.turn++;
    this.request?.abort();
    this.request = null;
  }

  private show(state: State) {
    this.current = state;
    this.host.requestUpdate();
  }
}

async function readText(file: File) {
  try {
    return await file.text();
  } catch {
    return null;
  }
}
