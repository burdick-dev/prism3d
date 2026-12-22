import { type ChangeEvent, type FormEvent, useEffect, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { type FileProblem, fileProblem } from "../data/import-file";
import { discoveryDetails, type ImportSource, InvalidFile, needsSignIn, type ProjectImport } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { useImportDestination } from "../data/use-destination";
import { useLibrary, useSaveProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { type ImportContext, LIBRARY, navigateProjects, projectAddress } from "../location";
import { SaveTo } from "./destination";
import { InboxPicker } from "./inbox-picker";
import { Intake } from "./intake";
import { LibraryHeading, LibraryReadFeedback, LibrarySignIn, NoStorageLocation } from "./parts";

export function ImportPage({ focus, context }: { focus: boolean; context?: ImportContext | undefined }) {
  const library = useLibrary();
  if (needsSignIn(library.error)) return <LibrarySignIn />;
  // Discover's listing handoff keeps its own metadata and retry contract.
  const listing = new URLSearchParams(window.location.search).get("source") === "listing";
  if (!library.data?.storage_configured) {
    return (
      <>
        <LibraryHeading title={listing ? "Import 3MF" : "Add to Library"} focus={focus} />
        <StorageFeedback library={library} />
      </>
    );
  }
  if (!listing) return <Intake library={library.data} focus={focus} />;
  return (
    <>
      <LibraryHeading title="Import 3MF" focus={focus} />
      <ImportForm context={context} />
    </>
  );
}

function StorageFeedback({ library }: { library: ReturnType<typeof useLibrary> }) {
  return (
    <>
      <LibraryReadFeedback
        query={library}
        loading="Checking storage locations…"
        failure="Could not check if storage is configured."
      />
      {library.data?.storage_configured === false && <NoStorageLocation />}
      <div>
        <Cancel />
      </div>
    </>
  );
}

function useImportSelection(save: ReturnType<typeof useSaveProject>) {
  const [selection, setSelection] = useState<ImportSource | null>(null);
  const [localInput, resetLocalInput] = useState(0);
  const rejected = save.error instanceof InvalidFile;
  useEffect(() => {
    if (rejected) resetLocalInput((key) => key + 1);
  }, [rejected]);

  function select(input: ImportSource | null) {
    if (input?.kind === "inbox") resetLocalInput((key) => key + 1);
    if (rejected) save.reset();
    setSelection(input);
  }

  return { source: rejected ? null : selection, localInput, select };
}

function ImportForm({ context }: { context?: ImportContext | undefined }) {
  const save = useSaveProject();
  const choice = useImportDestination(save, (project) => navigateProjects(projectAddress(project.id), true));
  const file = useImportSelection(save);
  const [fields, setFields] = useState({ title: "", source_url: "", creator: "", license: "" });
  const discovery = matchingDiscovery(context, fields.source_url);
  const draft = save.isPending ? null : importDraft(file.source, { ...fields, discovery });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (draft) choice.submit(draft);
  }

  return (
    <form className="project-panel library-import" aria-label="Import 3MF" onSubmit={submit}>
      <p>Choose a completed 3MF and its listing.</p>
      <SaveTo choice={choice} />
      <fieldset disabled={!!choice.pinned}>
        <ImportFile {...file} />
        <Attribution fields={fields} update={setFields} filename={file.source?.file.name} matched={!!discovery} />
      </fieldset>
      <ImportFeedback save={save} />
      <ImportActions save={save} choice={choice} hasDraft={!!draft} />
    </form>
  );
}

function matchingDiscovery(context: ImportContext | undefined, source: string) {
  const match = context?.results?.find(({ url }) => source.trim() === url);
  return match && discoveryDetails(match);
}

type Details = Pick<ProjectImport, "title" | "source_url" | "creator" | "license">;

function Attribution({
  fields,
  update,
  filename,
  matched,
}: {
  fields: Details;
  update: (fields: Details) => void;
  filename?: string | undefined;
  matched: boolean;
}) {
  function change(name: keyof Details) {
    return (event: ChangeEvent<HTMLInputElement>) => update({ ...fields, [name]: event.currentTarget.value });
  }

  return (
    <>
      <Field
        label="Project name"
        hint="Optional. Leave blank to use the 3MF title, the matching Discover title, or the filename."
        placeholder={filename?.replace(/\.3mf$/i, "").trim()}
        value={fields.title}
        onChange={change("title")}
      />
      <Field
        label="Original listing URL"
        hint="Use an http:// or https:// address. This is for attribution only."
        type="url"
        required
        value={fields.source_url}
        onChange={change("source_url")}
      />
      {matched ? <p>Using the matching Discover result for fallback details.</p> : null}
      <div className="library-optional">
        <Field label="Creator (optional)" value={fields.creator} onChange={change("creator")} />
        <Field label="License (optional)" value={fields.license} onChange={change("license")} />
      </div>
    </>
  );
}

function importDraft(source: ImportSource | null, fields: Omit<ProjectImport, "source" | "import_id" | "destination">) {
  const title = fields.title.trim();
  const source_url = fields.source_url.trim();
  if (!source || !webUrl(source_url)) return null;
  return { ...fields, source, title, source_url, creator: fields.creator.trim(), license: fields.license.trim() };
}

function ImportFeedback({ save }: { save: ReturnType<typeof useSaveProject> }) {
  if (save.isError) return <Banner>{save.error.message}</Banner>;
  if (save.isPending) return <p role="status">Saving project…</p>;
  return null;
}

function ImportFile({ source, localInput, select }: ReturnType<typeof useImportSelection>) {
  return (
    <>
      <LocalFile key={localInput} required={source?.kind !== "inbox"} select={select} />
      <InboxPicker action="Select" onSelect={select} />
      {source?.kind === "inbox" ? (
        <p className="inbox-selection" role="status">
          Selected from {source.inbox}: <strong>{source.file.name}</strong> · {projectSize(source.file.size)}
        </p>
      ) : null}
    </>
  );
}

function ImportActions({
  save,
  choice,
  hasDraft,
}: {
  save: ReturnType<typeof useSaveProject>;
  choice: ReturnType<typeof useImportDestination>;
  hasDraft: boolean;
}) {
  const retry = save.isError && choice.pinned;
  return (
    <div className="project-chips">
      <Cancel disabled={save.isPending} />
      <Button type="submit" disabled={!hasDraft || !choice.destination}>
        {retry ? "Retry import" : "Save project"}
      </Button>
    </div>
  );
}

function LocalFile({ required, select }: { required: boolean; select: (source: ImportSource | null) => void }) {
  const [problem, setProblem] = useState<FileProblem | null>(null);

  function choose({ currentTarget }: ChangeEvent<HTMLInputElement>) {
    const files = currentTarget.files;
    const error = files?.length ? fileProblem(files, false) : null;
    setProblem(error);
    if (error) {
      currentTarget.value = "";
      select(null);
      return;
    }
    const file = files?.[0];
    select(file ? { kind: "local", file } : null);
  }

  return (
    <>
      <Field
        label="3MF file"
        type="file"
        accept=".3mf"
        required={required}
        aria-invalid={problem ? true : undefined}
        onChange={choose}
      />
      {problem ? <Banner code={problem.code}>{problem.message}</Banner> : null}
    </>
  );
}

function Cancel({ disabled }: { disabled?: boolean }) {
  return (
    <Button type="button" variant="secondary" disabled={disabled} onClick={() => navigateProjects(LIBRARY, true)}>
      Cancel
    </Button>
  );
}
