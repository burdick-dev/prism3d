import { html, nothing } from "lit";
import { type ProjectHistory, revisionChoices } from "../project-files/file-api";
import { intakeClass } from "./ui";

function candidates(history?: ProjectHistory) {
  if (!history) return [];
  const labels = new Map(revisionChoices(history).map(({ id, label }) => [id, label]));
  return history.files.flatMap(({ revisions }) =>
    revisions.map(({ id, file_name, size, sha256, attribution }) => ({
      id,
      label: labels.get(id),
      profile: attribution?.embedded.profile_title,
      name: file_name.toLowerCase(),
      listing: attribution?.user.source_url,
      size,
      sha256,
    })),
  );
}

type Candidate = ReturnType<typeof candidates>[number];

// Web Crypto needs a contiguous buffer. Bound only the optional comparison,
// never the file eligible for the actual save.
const comparisonBufferBytes = 64 * 1024 * 1024;

async function digest(file: File) {
  if (!crypto.subtle || file.size > comparisonBufferBytes) return null;
  const hash = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
  return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function reasons(saved: Candidate, name: string, listing: string, hash?: string | null) {
  const matches = [];
  if (hash && hash === saved.sha256) matches.push("Same bytes");
  if (listing && listing === saved.listing) matches.push("Same listing");
  if (saved.name === name) matches.push("Same name");
  return matches;
}

/** Hints only; matching bytes or listing never changes placement or parent. */
export class DownloadMatches {
  private file: File | undefined;
  private run: object | undefined;
  private hash: string | null | undefined;

  constructor(private readonly changed: () => void) {}

  use(history?: ProjectHistory, file?: File) {
    const comparable =
      file && candidates(history).some(({ size, sha256 }) => size === file.size && sha256) ? file : undefined;
    if (this.file === comparable) return;
    this.clear();
    this.file = comparable;
    if (comparable) void this.read(comparable);
  }

  clear() {
    this.file = undefined;
    this.run = undefined;
    this.hash = undefined;
  }

  private async read(file: File) {
    const run = {};
    this.run = run;
    const hash = await digest(file).catch(() => null);
    if (this.run !== run) return;
    this.hash = hash;
    this.changed();
  }

  render(history?: ProjectHistory, file?: File, listing = "", parentId?: string) {
    if (!file) return nothing;
    const matches = candidates(history).flatMap((saved) => {
      const why = reasons(saved, file.name.toLowerCase(), listing, this.hash);
      return why.length ? [{ ...saved, why }] : [];
    });
    return html`<div aria-live="polite" class=${intakeClass("comparison")}>
      ${this.hash === null ? html`<p>Could not compare file contents on this device.</p>` : nothing}
      ${
        matches.length
          ? html`<fieldset aria-label="Matching saves" class=${intakeClass("content")}>
        <legend>Matching saves</legend><ul class=${intakeClass("comparison-list")}>
        ${matches.map(
          ({
            id,
            label,
            profile,
            why,
          }) => html`<li><bdi>${label}</bdi>${profile ? html`<bdi> · ${profile}</bdi>` : nothing}
          <div>${why.join(" · ")}${parentId === id ? " · Chosen parent" : nothing}</div></li>`,
        )}</ul>
        <p>${
          parentId
            ? "This creates a revision from the chosen parent. For a separate profile, cancel and use Add file."
            : "This will create a separate file, even if the contents match."
        }</p>
      </fieldset>`
          : nothing
      }
    </div>`;
  }
}
