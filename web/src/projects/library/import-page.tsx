import { type ChangeEvent, type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import {
  discoveryDetails,
  type ImportSource,
  type InboxSource,
  InvalidImport,
  type ProjectImport,
} from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { useImportDestination } from "../data/use-destination";
import { useLibrary, useSaveProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { type ImportContext, LIBRARY, navigateProjects, projectAddress } from "../location";
import { SaveTo } from "./destination";
import { InboxPicker } from "./inbox-picker";
import { LibraryHeading, LibraryReadFeedback, NoStorageLocation } from "./parts";

export function ImportPage({ focus, context }: { focus: boolean; context?: ImportContext }) {
  const library = useLibrary();
  const canImport = library.data?.storage_configured;
  return (
    <>
      <LibraryHeading title="Import 3MF" focus={focus} />
      {canImport ? (
        <ImportForm context={context} />
      ) : (
        <>
          <LibraryReadFeedback
            query={library}
            loading="Checking storage locations…"
            failure="Could not check if storage is configured."
          />
          {canImport === false ? <NoStorageLocation /> : null}
          <div>
            <Cancel />
          </div>
        </>
      )}
    </>
  );
}

function ImportForm({ context }: { context?: ImportContext }) {
  const [selection, setSelection] = useState<ImportSource | null>(null);
  const [title, setTitle] = useState("");
  const [source, setSource] = useState("");
  const [creator, setCreator] = useState("");
  const [license, setLicense] = useState("");
  const save = useSaveProject();
  const choice = useImportDestination(save, (project) => navigateProjects(projectAddress(project.id), true));
  const match = context?.results.find(({ url }) => source.trim() === url);
  const discovery = match && discoveryDetails(match);
  const selected = save.error instanceof InvalidImport && selection?.kind === "inbox" ? null : selection;
  const draft = save.isPending
    ? null
    : importDraft(selected, { title, source_url: source, creator, license, discovery });

  function select(input: ImportSource | null) {
    if (save.error instanceof InvalidImport) save.reset();
    setSelection(input);
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (draft) choice.submit(draft);
  }

  return (
    <form className="project-panel library-import" aria-label="Import 3MF" onSubmit={submit}>
      <p>Choose a 3MF file and record where it came from.</p>
      <SaveTo choice={choice} />
      <fieldset disabled={!!choice.pinned}>
        <ImportFile source={selected} onSelect={select} />
        <Field
          label="Project name"
          hint="Optional. Leave blank to use the 3MF title, the matching Discover title, or the filename."
          placeholder={selected?.file.name.replace(/\.3mf$/i, "").trim()}
          value={title}
          onChange={(event) => setTitle(event.currentTarget.value)}
        />
        <Field
          label="Original listing URL"
          hint="Use an http:// or https:// address. This is for attribution only."
          type="url"
          required
          value={source}
          onChange={(event) => setSource(event.currentTarget.value)}
        />
        {match ? <p>Using the matching Discover result for fallback details.</p> : null}
        <div className="library-optional">
          <Field
            label="Creator (optional)"
            value={creator}
            onChange={(event) => setCreator(event.currentTarget.value)}
          />
          <Field
            label="License (optional)"
            value={license}
            onChange={(event) => setLicense(event.currentTarget.value)}
          />
        </div>
      </fieldset>
      <ImportFeedback save={save} />
      <div className="project-chips">
        <Cancel disabled={save.isPending} />
        <Button type="submit" disabled={!draft || !choice.destination}>
          {choice.interrupted ? "Retry import" : "Save project"}
        </Button>
      </div>
    </form>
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

function ImportFile({
  source,
  onSelect,
}: {
  source: ImportSource | null;
  onSelect: (source: ImportSource | null) => void;
}) {
  const [invalid, setInvalid] = useState(false);
  const [localInput, resetLocalInput] = useState(0);

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    const file = input.files?.[0] ?? null;
    const wrongType = file !== null && !/\.3mf$/i.test(file.name);
    if (wrongType) input.value = "";
    onSelect(!file || wrongType ? null : { kind: "local", file });
    setInvalid(wrongType);
  }

  function chooseInbox(selection: InboxSource) {
    resetLocalInput((key) => key + 1);
    setInvalid(false);
    onSelect(selection);
  }

  return (
    <>
      <Field
        key={localInput}
        label="3MF file"
        type="file"
        accept=".3mf"
        required={source?.kind !== "inbox"}
        aria-invalid={invalid || undefined}
        onChange={choose}
      />
      {invalid ? <Banner>Choose a .3mf file from your device.</Banner> : null}
      <InboxPicker action="Select" onSelect={chooseInbox} />
      {source?.kind === "inbox" ? (
        <p className="inbox-selection" role="status">
          Selected from {source.inbox}: <strong>{source.file.name}</strong> · {projectSize(source.file.size)}
        </p>
      ) : null}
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
