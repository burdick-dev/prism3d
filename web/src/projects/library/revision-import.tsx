import { Banner, Button, Field, Select } from "../../ui";
import { revisionChoices } from "../data/file-api";
import type { Library, Project } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { retained, type Snapshot, useRevisionImport } from "../data/use-revision-import";
import { Destination } from "./destination";
import { LibraryHeading, LibraryReadFeedback } from "./parts";
import { ReviewActions } from "./review-files";
import { RevisionCredit } from "./revision-credit";

type Props = { library: Library; scope?: string | undefined; cancel: () => void };
type Copy = ReturnType<typeof useRevisionImport>;

function ProjectPicker({
  label,
  projects,
  value,
  select,
}: {
  label: string;
  projects: Project[];
  value: string;
  select: (id: string) => void;
}) {
  return (
    <Select label={label} value={value} onChange={(event) => select(event.currentTarget.value)}>
      <option value="">Choose a project</option>
      {projects.map((project) => (
        <option key={project.id} value={project.id}>
          {project.title} · {project.location_name} · {project.file_name}
        </option>
      ))}
    </Select>
  );
}

function RevisionPicker({ source, value, select }: { source: Snapshot; value: string; select: (id: string) => void }) {
  const choices = revisionChoices(source.history);
  const revisions = new Map(
    source.history.files.flatMap(({ revisions }) => revisions.map((rev) => [rev.id, rev] as const)),
  );
  const selected = revisions.get(value);
  return (
    <>
      <Select label="Saved revision" value={value} onChange={(event) => select(event.currentTarget.value)}>
        <option value="">Choose an exact save</option>
        {choices.map(({ id, label }) => {
          const available = retained(revisions.get(id));
          return (
            <option key={id} value={id} disabled={!available}>
              {label}
              {available ? "" : " · No retained original"}
            </option>
          );
        })}
      </Select>
      {selected && (
        <>
          <p>
            {selected.file_name} · {projectSize(selected.size)}
          </p>
          <RevisionCredit label={selected.file_name} attribution={selected.attribution} />
        </>
      )}
    </>
  );
}

function CopyDestination({ copy, projects }: { copy: Copy; projects: Project[] }) {
  const { model, setModel, name, rename } = copy;
  return (
    <>
      <Select
        label="Start as"
        value={model ? "model" : "project"}
        onChange={(event) => setModel(event.currentTarget.value === "model")}
      >
        <option value="project">New project</option>
        <option value="model">New model</option>
      </Select>
      {model ? (
        <ModelDestination copy={copy} projects={projects} />
      ) : (
        <>
          <Field
            label="Project name"
            required
            value={name}
            maxLength={160}
            onChange={(event) => rename(event.currentTarget.value)}
          />
          <Destination choice={copy.choice} label="Save to" disabled={copy.save.locked} />
        </>
      )}
    </>
  );
}

function ModelDestination({ copy, projects }: { copy: Copy; projects: Project[] }) {
  const { destination, destinationId, choose, name, rename } = copy;
  return (
    <>
      <ProjectPicker label="Destination project" projects={projects} value={destinationId} select={choose} />
      <Field
        label="Model name"
        required
        value={name}
        maxLength={80}
        onChange={(event) => rename(event.currentTarget.value)}
      />
      {name.length > 80 && <Banner code="name_too_long">Use a model name of up to 80 characters.</Banner>}
      {destinationId && (
        <LibraryReadFeedback
          query={destination.query}
          loading="Checking destination…"
          failure="Could not load the destination."
        />
      )}
      {destination.current && (
        <p>
          Save to <strong>{destination.current.project.location_name}</strong>
        </p>
      )}
    </>
  );
}

function CopyFeedback({ save, refresh }: Copy) {
  if (save.pending) return <p role="status">Copying the saved revision…</p>;
  if (!save.error) return null;
  return (
    <>
      <Banner code={save.code}>{save.error}</Banner>
      {!save.locked && (
        <Button type="button" variant="secondary" onClick={refresh}>
          Refresh selection
        </Button>
      )}
    </>
  );
}

function ConfirmCopy({ copy, cancel }: { copy: Copy; cancel: () => void }) {
  const { save, changed } = copy;
  return (
    <ReviewActions
      save={save}
      ready={!!copy.plan && !changed && !save.locked}
      submit={copy.submit}
      cancel={save.locked ? undefined : cancel}
    />
  );
}

export function RevisionImport(props: Props) {
  const copy = useRevisionImport(props.library, props.scope);
  const { save, source, sourceId, changed } = copy;
  const projects = props.library.projects.filter((item) => item.can_move);
  return (
    <>
      <LibraryHeading title="From a saved revision" focus />
      <form
        className="intake-grid"
        aria-label="Start from a saved revision"
        onSubmit={(event) => event.preventDefault()}
      >
        <fieldset className="card intake-panel" disabled={save.locked}>
          <h3 className="library-subtitle">Choose a starting point</h3>
          <ProjectPicker label="Source project" projects={projects} value={sourceId} select={copy.changeSource} />
          {sourceId && (
            <LibraryReadFeedback
              query={source.query}
              loading="Loading revisions…"
              failure="Could not load the source project."
            />
          )}
          {source.current && <RevisionPicker source={source.current} value={copy.revision} select={copy.select} />}
          <CopyDestination copy={copy} projects={projects} />
        </fieldset>
        <aside className="card intake-panel">
          <h3 className="library-subtitle">An independent history</h3>
          <p>
            Library copies the exact original and its credit on the server. The source stays unchanged. No files leave
            your device.
          </p>
          <p>Use private projects you can edit. A new project is private to you.</p>
          {changed && <Banner>Your profile changed. Return to Library and start again.</Banner>}
          <CopyFeedback {...copy} />
          <ConfirmCopy copy={copy} cancel={props.cancel} />
        </aside>
      </form>
    </>
  );
}
