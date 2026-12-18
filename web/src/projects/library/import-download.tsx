import { type SyntheticEvent, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Banner, Button } from "../../ui";
import type { SearchResult } from "../data/api";
import { discoveryDetails, InvalidImport, newImportId, type ProjectImport } from "../data/library-api";
import { projectSize, projectSource } from "../data/project-presentation";
import { useSaveProject } from "../data/use-library";
import { navigateProjects, projectAddress } from "../location";
import { ResultThumbnail } from "../result-thumbnail";
import { DropZone } from "./drop-zone";
import "../../confirm-dialog.css";
import "./import-download.css";

export function ImportDownload({ result }: { result: SearchResult }) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  // Keep an unconfirmed attempt with its result, even if the dialog is dismissed.
  const save = useSaveProject();
  const interrupted = save.isError && !(save.error instanceof InvalidImport);

  function start() {
    setOpen(true);
    if (interrupted) return;
    // Ask synchronously, in the click gesture. A separate link remains usable
    // if a browser blocks popups or opens a tab instead.
    const width = Math.round(window.innerWidth * 0.8);
    const height = Math.round(window.innerHeight * 0.8);
    const left = Math.round(window.screenX + (window.innerWidth - width) / 2);
    const top = Math.round(window.screenY + (window.innerHeight - height) / 2);
    const features = `popup,width=${width},height=${height},left=${left},top=${top}`;
    const flags = "noopener,noreferrer";
    window.open(result.url, "_blank", window.innerWidth < 720 ? flags : `${flags},${features}`);
  }

  function dismiss() {
    if (!interrupted) save.reset();
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  return (
    <>
      <button type="button" className="project-open" ref={trigger} aria-haspopup="dialog" onClick={start}>
        {interrupted ? "Resume import" : "Import this model"}
      </button>
      {open ? createPortal(<ImportDialog result={result} save={save} dismiss={dismiss} />, document.body) : null}
    </>
  );
}

function useDropDialog() {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current;
    if (!node) return;
    node.showModal();
    // Prevent a missed drop (including one during a retry) from replacing the page.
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
  }, []);
  return dialog;
}

export function ImportDialog({
  result,
  save,
  dismiss,
}: {
  result: SearchResult;
  save: ReturnType<typeof useSaveProject>;
  dismiss: () => void;
}) {
  const dialog = useDropDialog();
  const title = useId();
  const source = projectSource(result.url);
  const submitting = useRef(false);

  function submit(draft: ProjectImport) {
    if (submitting.current) return;
    submitting.current = true;
    save.mutate(draft, {
      onSuccess: (project) => navigateProjects(projectAddress(project.id)),
      onError: () => {
        submitting.current = false;
      },
    });
  }

  function select(file: File) {
    submit({
      file,
      source_url: result.url,
      discovery: discoveryDetails(result),
      import_id: newImportId(),
      title: "",
      creator: "",
      license: "",
    });
  }

  function cancel() {
    if (submitting.current) return;
    dialog.current?.close();
    dismiss();
  }

  function handleClose({ currentTarget }: SyntheticEvent<HTMLDialogElement>) {
    // A platform close request isn't always cancelable, even during an upload.
    if (currentTarget.open || !currentTarget.isConnected) return;
    if (submitting.current) currentTarget.showModal();
    else dismiss();
  }

  return (
    <dialog
      className="dialog import-download"
      ref={dialog}
      aria-labelledby={title}
      closedby={save.isPending ? "none" : "closerequest"}
      onCancel={(event) => {
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        cancel();
      }}
      onClose={handleClose}
    >
      <div className="dialog-body">
        <header>
          <h2 id={title}>Import from {source.name}</h2>
          <Button type="button" variant="secondary" disabled={save.isPending} onClick={cancel}>
            Cancel
          </Button>
        </header>
        <Listing result={result} name={source.name} />
        <div className="import-destination">
          Save to <strong>Workshop Library</strong>
        </div>
        <ImportTransfer save={save} select={select} retry={submit} />
      </div>
    </dialog>
  );
}

function Listing({ result, name }: { result: SearchResult; name: string }) {
  return (
    <>
      <div className="import-listing">
        <ResultThumbnail src={result.thumbnail_url} />
        <div>
          <strong>{result.title}</strong>
          {result.snippet ? <p className="library-excerpt">{result.snippet}</p> : null}
        </div>
      </div>
      <div>
        <p>Choose a print profile on {name}, download its 3MF, then return here.</p>
        <a href={result.url} target="_blank" rel="noreferrer">
          Open {name} <span aria-hidden="true">↗</span>
        </a>
      </div>
    </>
  );
}

function ImportTransfer({
  save,
  select,
  retry,
}: {
  save: ReturnType<typeof useSaveProject>;
  select: (file: File) => void;
  retry: (draft: ProjectImport) => void;
}) {
  if (save.isIdle || save.error instanceof InvalidImport) {
    return (
      <>
        <DropZone onSelect={select} rejection={save.error?.message} />
        <p className="import-hint">
          Import starts when you drop or choose a file. Your local copy stays on your device.
        </p>
      </>
    );
  }
  const { file } = save.variables;
  return (
    <div className="import-transfer">
      <strong>{file.name}</strong>
      <span>{projectSize(file.size)}</span>
      {save.isError ? (
        <>
          <Banner>{save.error.message}</Banner>
          <Button type="button" autoFocus onClick={() => retry(save.variables)}>
            Retry import
          </Button>
        </>
      ) : (
        <div role="status" tabIndex={-1} ref={(node) => node?.focus()}>
          Saving to Workshop Library… Keep this window open.
          <progress aria-label="Saving project" />
        </div>
      )}
    </div>
  );
}
