import { useRef, useState } from "react";
import { DropZone } from "../../drop-zone";
import { Banner, Button } from "../../ui";
import type { SearchResult } from "../data/api";
import { type Entry, entry, member, type Review } from "../data/import-review";
import { designAccept, inspectSelection, type SelectedDesign, SelectionProblem } from "../data/import-selection";
import type { InboxSource, Library } from "../data/library-api";
import { DISCOVER, LIBRARY, navigateProjects, WORKSPACE } from "../location";
import { ProjectLink } from "../project-link";
import { InboxPicker } from "./inbox-picker";
import { LibraryHeading } from "./parts";
import { ReviewFiles } from "./review-files";
import { RevisionImport } from "./revision-import";
import "./intake.css";

function check(files: ArrayLike<File>, folder: boolean) {
  if (folder) return { code: "folder", message: "Choose the files inside the folder or add a ZIP." };
  if (!files.length) return { code: "no_files", message: "Drop files from your device, not a link." };
  return null;
}

function selection(sources: Entry["source"][], listing?: SearchResult): Review {
  const entries = sources.map((source) => {
    const item = entry(source);
    if (listing) item.credit.source_url = listing.url;
    return item;
  });
  return { entries, initial: entries[0]?.id ?? "", title: "", listing };
}

function append(review: Review, selected: SelectedDesign[]): Review {
  const previous = review.entries;
  if (selected.length + previous.length > 32) throw new Error("Choose up to 32 files for one project.");
  if (previous.some(member) && selected.some((item) => item.member)) {
    throw new Error("Save one ZIP at a time. Remove the first ZIP to replace it.");
  }
  const entries = [...previous, ...selected.map(entry)];
  return { ...review, entries };
}

export function useSelection(listing?: SearchResult) {
  const [review, update] = useState<Review>();
  const busy = useRef(false);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState<{ code?: string; message: string }>();

  async function select(files: File[]) {
    if (busy.current) return;
    busy.current = true;
    setReading(true);
    setError(undefined);
    try {
      const selected = await inspectSelection(files);
      update(review ? append(review, selected) : selection(selected, listing));
    } catch (cause) {
      setError(selectionError(cause));
    } finally {
      busy.current = false;
      setReading(false);
    }
  }

  const instructions = review
    ? { prompt: "Drop more files here", buttonLabel: "Add more files" }
    : { prompt: "Drop files here", buttonLabel: "Choose files" };
  const picker = (
    <>
      <DropZone
        multiple
        label="Design files"
        accept={designAccept}
        {...instructions}
        detail="One file, several files or a ZIP"
        release={["Release to review", "Nothing will be uploaded yet."]}
        disabled={reading}
        check={check}
        onSelect={select}
      />
      {reading && <p role="status">Checking files on this device…</p>}
      {error && <Banner code={error.code}>{error.message}</Banner>}
    </>
  );
  function inbox(source: InboxSource) {
    setError(undefined);
    update(selection([source], listing));
  }
  return { picker, reading, review, update, inbox };
}

function selectionError(cause: unknown) {
  if (cause instanceof SelectionProblem) return { code: cause.code, message: cause.message };
  return { message: cause instanceof Error ? cause.message : "Could not read the selected files." };
}

export function Intake({ library, focus }: { library: Library; focus: boolean }) {
  // A profile change during asynchronous ZIP inspection must not reassign the selection.
  const [scope] = useState(library.importScope);
  const [copying, copy] = useState(false);
  const selection = useSelection();
  const { picker, reading, review, update } = selection;
  if (copying) return <RevisionImport library={library} scope={scope} cancel={() => copy(false)} />;
  if (review) {
    return (
      <ReviewFiles library={library} scope={scope} review={review} update={update} reading={reading}>
        {picker}
      </ReviewFiles>
    );
  }
  return (
    <Chooser
      library={library}
      focus={focus}
      selection={selection}
      canCopy={!!scope && library.projects.some((project) => project.can_move)}
      startCopy={() => copy(true)}
    />
  );
}

type ChooserProps = {
  library: Library;
  focus: boolean;
  selection: ReturnType<typeof useSelection>;
  canCopy: boolean;
  startCopy: () => void;
};

function Chooser({ library, focus, selection, canCopy, startCopy }: ChooserProps) {
  const { picker, reading, inbox } = selection;
  return (
    <>
      <LibraryHeading title="Add to Library" focus={focus} />
      <div className="intake-grid">
        <section className="card intake-panel">
          <p className="project-label">From this device</p>
          <h3 className="library-subtitle">Drop files to add them</h3>
          <p>Nothing is sent until you choose Save to Library on the next screen.</p>
          {library.importScope ? picker : <Banner>Reload Library to check your profile before choosing files.</Banner>}
          <p>Native CAD, STEP, IGES, STL, OBJ, PLY and 3MF</p>
          {canCopy && (
            <button
              type="button"
              className="intake-link"
              aria-label="From a saved revision"
              disabled={reading}
              onClick={startCopy}
            >
              From a saved revision
              <small>Start a project or a new model from a file already in Library.</small>
            </button>
          )}
          <ProjectLink className="intake-link" href={`${WORKSPACE}?new=link`}>
            Save a link only
            <small>Keep the address in My Designs without copying the file.</small>
          </ProjectLink>
          <div>
            <Button type="button" onClick={() => navigateProjects(LIBRARY, true)}>
              Back to Library
            </Button>
          </div>
        </section>
        <aside className="card intake-panel">
          <p className="project-label">Details</p>
          <h3 className="library-subtitle">Other places to get files</h3>
          <p>Already downloaded a design? Drop it here and add the original listing and credit during review.</p>
          <ProjectLink className="intake-link" href={DISCOVER}>
            Community downloads
            <small>Find a design and download it on the original site.</small>
          </ProjectLink>
          {library.importScope && <InboxPicker action="Select" onSelect={inbox} disabled={reading} />}
        </aside>
      </div>
    </>
  );
}
