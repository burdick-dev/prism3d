import { type MouseEvent, type SyntheticEvent, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Banner, Button } from "../../ui";
import { listingTitle, type SearchResult } from "../data/api";
import { useGroupImport } from "../data/group-import";
import type { Review } from "../data/import-review";
import { projectSource } from "../data/project-presentation";
import { useLibrary } from "../data/use-library";
import { navigateProjects, projectAddress } from "../location";
import { ResultThumbnail } from "../result-thumbnail";
import { InboxPicker } from "./inbox-picker";
import { useSelection } from "./intake";
import { ReviewForm } from "./review-files";
import "../../confirm-dialog.css";
import "./import-download.css";

function openListing(url: string) {
  // Ask in the click gesture. A normal link remains if the browser blocks the popup.
  const width = Math.round(window.innerWidth * 0.8);
  const height = Math.round(window.innerHeight * 0.8);
  const left = Math.round(window.screenX + (window.innerWidth - width) / 2);
  const top = Math.round(window.screenY + (window.innerHeight - height) / 2);
  const features = `popup,width=${width},height=${height},left=${left},top=${top}`;
  const flags = "noopener,noreferrer";
  window.open(url, "_blank", window.innerWidth < 720 ? flags : `${flags},${features}`);
}

export function useImportDownload(result: SearchResult) {
  const [open, setOpen] = useState(false);
  const [resume, setResume] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  function start(event: MouseEvent<HTMLButtonElement>) {
    trigger.current = event.currentTarget;
    setOpen(true);
    if (!resume) openListing(result.url);
  }

  function dismiss(keep: boolean) {
    setResume(keep);
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  // Only a dismissed error keeps its pinned files, destination and receipt
  // alive. Closing the dialog never starts another transfer.
  return {
    action: (
      <button type="button" className="project-open" aria-haspopup="dialog" onClick={start}>
        {resume ? "Resume import" : "Import this model"}
      </button>
    ),
    dialog:
      open || resume
        ? createPortal(<ImportDialog result={result} open={open} dismiss={dismiss} />, document.body)
        : null,
  };
}

function useDropDialog(open: boolean) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current;
    if (!node || !open) return;
    node.showModal();
    function preventNavigation(event: globalThis.DragEvent) {
      event.preventDefault();
    }
    document.addEventListener("dragover", preventNavigation);
    document.addEventListener("drop", preventNavigation);
    return () => {
      document.removeEventListener("dragover", preventNavigation);
      document.removeEventListener("drop", preventNavigation);
      node.close();
    };
  }, [open]);
  return dialog;
}

type Props = { result: SearchResult; open: boolean; dismiss: (keep: boolean) => void };

function ImportDialog({ result, open, dismiss }: Props) {
  const dialog = useDropDialog(open);
  const title = useId();
  const source = projectSource(result.url);
  const selection = useSelection(result);
  const save = useGroupImport((id) => navigateProjects(projectAddress(id)));

  function cancel() {
    if (save.busy.current) return;
    dialog.current?.close();
    dismiss(!!selection.review && !!save.error);
  }

  function handleCancel(event: SyntheticEvent<HTMLDialogElement>) {
    // A file picker also emits a bubbling cancel event.
    if (event.target !== event.currentTarget) return;
    event.preventDefault();
    cancel();
  }

  function close(node: HTMLDialogElement) {
    if (node.open || !node.isConnected) return;
    if (save.busy.current) node.showModal();
    else cancel();
  }

  return (
    <dialog
      className="dialog import-download"
      data-review={!!selection.review}
      ref={dialog}
      aria-labelledby={title}
      closedby={save.pending ? "none" : "closerequest"}
      onCancel={handleCancel}
      onClose={({ currentTarget }) => {
        if (open) close(currentTarget);
      }}
    >
      <div className="dialog-body">
        <header>
          <h2 id={title}>Import from {source.name}</h2>
          {!selection.review && (
            <Button type="button" variant="secondary" onClick={cancel}>
              Cancel
            </Button>
          )}
        </header>
        <Listing result={result} name={source.name} />
        <DownloadSelection selection={selection} save={save} cancel={cancel} />
      </div>
    </dialog>
  );
}

type DownloadProps = {
  selection: ReturnType<typeof useSelection>;
  save: ReturnType<typeof useGroupImport>;
  cancel: () => void;
};

function DownloadSelection({ selection, save, cancel }: DownloadProps) {
  const { data: library } = useLibrary({ enabled: false });
  const [scope] = useState(library?.importScope);
  const [folder, setFolder] = useState<string>();
  const { picker, reading, review, inbox } = selection;
  function update(next?: Review) {
    if (!next) save.reset();
    selection.update(next);
  }
  if (!library || !scope) return <Banner>Reload Library to check your profile before selecting files.</Banner>;
  if (review) {
    return (
      <ReviewForm
        library={library}
        scope={scope}
        review={review}
        update={update}
        reading={reading}
        save={save}
        cancel={cancel}
      >
        {picker}
      </ReviewForm>
    );
  }
  return (
    <InboxPicker
      action="Select"
      initialInbox={folder}
      onSelect={(source) => {
        setFolder(source.inbox);
        inbox(source);
      }}
      disabled={reading}
    >
      {picker}
      <p className="import-hint">
        Nothing is sent until you choose Save to Library. Your local copy stays on your device.
      </p>
    </InboxPicker>
  );
}

function downloadStep(name: string) {
  if (name === "MakerWorld") return "Choose a print profile on MakerWorld or download the design files.";
  if (name === "Printables") return "Check the model’s files on Printables and download the ones you need.";
  return `Download the design from ${name}.`;
}

function Listing({ result, name }: { result: SearchResult; name: string }) {
  return (
    <>
      <div className="import-listing">
        <ResultThumbnail src={result.thumbnail_url} />
        <div>
          <strong>{listingTitle(result)}</strong>
          {result.snippet ? <p className="library-excerpt">{result.snippet}</p> : null}
        </div>
      </div>
      <div>
        <p>{downloadStep(name)} Sign in there if needed, then return here.</p>
        <a href={result.url} target="_blank" rel="noreferrer">
          Open {name} <span aria-hidden="true">↗</span>
        </a>
      </div>
    </>
  );
}
