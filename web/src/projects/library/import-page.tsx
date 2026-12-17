import { type ChangeEvent, type FormEvent, useRef, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { useLibrary, useSaveProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { LIBRARY, navigateProjects, projectAddress } from "../location";
import { LibraryError, LibraryHeading, NoObjectStorage } from "./parts";

export function ImportPage({ focus }: { focus: boolean }) {
  const library = useLibrary();
  const canImport = library.data?.storage_configured;
  return (
    <>
      <LibraryHeading title="Import 3MF" focus={focus} />
      {canImport ? (
        <ImportForm />
      ) : (
        <>
          {library.isPending ? <p role="status">Checking object storage…</p> : null}
          {library.isError ? (
            <LibraryError busy={library.isFetching} retry={() => void library.refetch()}>
              Could not check if object storage is configured.
            </LibraryError>
          ) : null}
          {canImport === false ? <NoObjectStorage /> : null}
          <div>
            <Cancel />
          </div>
        </>
      )}
    </>
  );
}

function ImportForm() {
  const [file, setFile] = useState<File | null>(null);
  const [editedTitle, setEditedTitle] = useState<string | null>(null);
  const [source, setSource] = useState("");
  const [creator, setCreator] = useState("");
  const [license, setLicense] = useState("");
  const importId = useRef<string | null>(null);
  const save = useSaveProject();
  const title = editedTitle ?? file?.name.replace(/\.3mf$/i, "").trim() ?? "";
  const draft =
    file && title.trim() && webUrl(source.trim())
      ? { file, title: title.trim(), source_url: source.trim(), creator: creator.trim(), license: license.trim() }
      : null;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft || save.isPending) return;
    importId.current ??= newImportId();
    save.mutate(
      { ...draft, import_id: importId.current },
      { onSuccess: (project) => navigateProjects(projectAddress(project.id), true) },
    );
  }

  return (
    <form
      className="project-panel library-import"
      aria-label="Import 3MF"
      onSubmit={submit}
      onChange={() => {
        // An edited draft is a new attempt; submitting unchanged after an error is a retry.
        importId.current = null;
      }}
    >
      <p>Choose a local 3MF file and record where it came from.</p>
      <fieldset disabled={save.isPending}>
        <ImportFile onSelect={setFile} />
        <Field
          label="Project name"
          required
          value={title}
          onChange={(event) => setEditedTitle(event.currentTarget.value)}
        />
        <Field
          label="Original listing URL"
          hint="Use an http:// or https:// address. This is for attribution only; the file comes from your device."
          type="url"
          required
          value={source}
          onChange={(event) => setSource(event.currentTarget.value)}
        />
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
      {save.isError ? <Banner>{save.error.message}</Banner> : null}
      {save.isPending ? <p role="status">Saving project…</p> : null}
      <div className="project-chips">
        <Cancel disabled={save.isPending} />
        <Button type="submit" disabled={!draft || save.isPending}>
          Save project
        </Button>
      </div>
    </form>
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

/** Use secure randomness for a version 4 UUID even on local installations served over HTTP. */
function newImportId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}
