import { type ChangeEvent, type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { discoveryDetails, type ProjectImport } from "../data/library-api";
import { useImportDestination } from "../data/use-destination";
import { useLibrary, useSaveProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { type ImportContext, LIBRARY, navigateProjects, projectAddress } from "../location";
import { SaveTo } from "./destination";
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
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [source, setSource] = useState("");
  const [creator, setCreator] = useState("");
  const [license, setLicense] = useState("");
  const save = useSaveProject();
  const choice = useImportDestination(save, (project) => navigateProjects(projectAddress(project.id), true));
  const match = context?.results.find(({ url }) => source.trim() === url);
  const discovery = match && discoveryDetails(match);
  const draft = save.isPending ? null : importDraft(file, { title, source_url: source, creator, license, discovery });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (draft) choice.submit(draft);
  }

  return (
    <form className="project-panel library-import" aria-label="Import 3MF" onSubmit={submit}>
      <p>Choose a local 3MF file and record where it came from.</p>
      <SaveTo choice={choice} />
      <fieldset disabled={!!choice.pinned}>
        <ImportFile onSelect={setFile} />
        <Field
          label="Project name"
          hint="Optional. Leave blank to use the 3MF title, the matching Discover title, or the filename."
          placeholder={file?.name.replace(/\.3mf$/i, "").trim()}
          value={title}
          onChange={(event) => setTitle(event.currentTarget.value)}
        />
        <Field
          label="Original listing URL"
          hint="Use an http:// or https:// address. This is for attribution only; the file comes from your device."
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
      <ImportActions save={save} choice={choice} hasDraft={!!draft} />
    </form>
  );
}

function importDraft(file: File | null, fields: Omit<ProjectImport, "file" | "import_id" | "destination">) {
  const title = fields.title.trim();
  const source_url = fields.source_url.trim();
  if (!file || !webUrl(source_url)) return null;
  return { ...fields, file, title, source_url, creator: fields.creator.trim(), license: fields.license.trim() };
}

function ImportFeedback({ save }: { save: ReturnType<typeof useSaveProject> }) {
  if (save.isError) return <Banner>{save.error.message}</Banner>;
  if (save.isPending) return <p role="status">Saving project…</p>;
  return null;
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

function ImportFile({ onSelect }: { onSelect: (file: File | null) => void }) {
  const [invalid, setInvalid] = useState(false);

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    const file = input.files?.[0] ?? null;
    const wrongType = file !== null && !/\.3mf$/i.test(file.name);
    if (wrongType) input.value = "";
    onSelect(wrongType ? null : file);
    setInvalid(wrongType);
  }

  return (
    <>
      <Field
        label="3MF file"
        type="file"
        accept=".3mf"
        required
        aria-invalid={invalid || undefined}
        onChange={choose}
      />
      {invalid ? <Banner>Choose a .3mf file from your device.</Banner> : null}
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
