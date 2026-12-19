import { type SyntheticEvent, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Banner, Button } from "../../ui";
import { listingTitle, type SearchResult } from "../data/api";
import { discoveryDetails, type ImportSource, InvalidFile, type ProjectImport } from "../data/library-api";
import { projectSize, projectSource } from "../data/project-presentation";
import { useImportDestination } from "../data/use-destination";
import { useSaveProject } from "../data/use-library";
import { navigateProjects, projectAddress } from "../location";
import { ResultThumbnail } from "../result-thumbnail";
import { SaveTo } from "./destination";
import { DropZone } from "./drop-zone";
import { InboxPicker } from "./inbox-picker";
import "../../confirm-dialog.css";
import "./import-download.css";

export function ImportDownload({ result }: { result: SearchResult }) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  // Keep an unconfirmed attempt with its result, even if the dialog is dismissed.
  const save = useSaveProject();
  const resumable = save.isError && !(save.error instanceof InvalidFile);

  function start() {
    setOpen(true);
    if (resumable) return;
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
    if (!resumable) save.reset();
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  return (
    <>
      <button type="button" className="project-open" ref={trigger} aria-haspopup="dialog" onClick={start}>
        {resumable ? "Resume import" : "Import this model"}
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
  const choice = useImportDestination(save, (project) => navigateProjects(projectAddress(project.id)));
  const { submitting, submit } = choice;

  function select(source: ImportSource) {
    submit({
      source,
      source_url: result.url,
      discovery: discoveryDetails(result),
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
        <SaveTo choice={choice} />
        <ImportTransfer save={save} destination={choice.destination?.name} select={select} retry={submit} />
      </div>
    </dialog>
  );
}

function downloadStep(name: string) {
  if (name === "MakerWorld") return "Choose a print profile on MakerWorld and download its 3MF.";
  if (name === "Printables") return "Check the model’s files on Printables and download a 3MF if available.";
  return `Download a 3MF from ${name} if available.`;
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
      <p>Check that you have permission to store this file. If unsure, cancel and save just the link in My Designs.</p>
    </>
  );
}

type DownloadPickerProps = {
  save: ReturnType<typeof useSaveProject>;
  destination?: string;
  select: (source: ImportSource) => void;
};

function DownloadPicker({ save, destination, select }: DownloadPickerProps) {
  const previous = save.variables?.source;
  return (
    <InboxPicker
      action="Import"
      onSelect={select}
      disabled={!destination}
      initialInbox={previous?.kind === "inbox" ? previous.inbox : undefined}
    >
      <DropZone
        destination={destination}
        onSelect={(file) => select({ kind: "local", file })}
        rejection={save.error?.message}
      />
      <p className="import-hint">
        Dropping or choosing a file immediately uploads it with the listing details. Your local copy stays on your
        device.
      </p>
    </InboxPicker>
  );
}

function ImportTransfer({
  save,
  destination,
  select,
  retry,
}: DownloadPickerProps & {
  retry: (draft: ProjectImport) => void;
}) {
  if (save.isIdle || save.error instanceof InvalidFile) {
    return <DownloadPicker save={save} destination={destination} select={select} />;
  }
  const { file } = save.variables.source;
  return (
    <div className="import-transfer">
      <strong>{file.name}</strong>
      <span>{projectSize(file.size)}</span>
      {save.isError ? (
        <>
          <Banner>{save.error.message}</Banner>
          <Button type="button" disabled={!destination} autoFocus onClick={() => retry(save.variables)}>
            Retry import
          </Button>
        </>
      ) : (
        <div role="status" tabIndex={-1} ref={(node) => node?.focus()}>
          Saving to {destination}… Keep this window open.
          <progress aria-label="Saving project" />
        </div>
      )}
    </div>
  );
}
