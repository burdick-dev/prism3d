import { useState } from "react";
import { Banner, Button, PageHeader, Select } from "../../ui";
import type { Design, DesignQueue, LibraryTarget } from "../data/designs";
import type { Project } from "../data/library-api";
import type { DesignWrite } from "../data/use-designs";
import { denied, type Kind, kinds, useReferenceChoices, useReferenceProjects } from "../data/use-references";
import { projectAddress } from "../location";
import type { Show } from "./navigation";
import { Preview } from "./preview";
import { ReadFailure } from "./selection";

export type PickProps = {
  queue: DesignQueue;
  item?: Design;
  projectId?: string | undefined;
  write: DesignWrite;
  show: Show;
};

function linkedProject(item?: Design) {
  const target = item?.target;
  return target && "project_id" in target ? target.project_id : undefined;
}

function initialProject({ projectId, item }: PickProps) {
  return projectId ?? linkedProject(item) ?? "";
}

export function Picker(props: PickProps) {
  const { item, show, projectId } = props;
  const [selected, select] = useState(() => initialProject(props));
  const [target, pick] = useState<LibraryTarget>();
  function cancel() {
    if (item) return show({ kind: "detail", id: item.id }, "link-design");
    if (projectId) return show({ kind: "list" });
    show({ kind: "choose" }, "pick-design");
  }
  return (
    <>
      <PageHeader title="Choose a reference" />
      <div className="workspace-panels">
        <div className="card project-panel">
          <p className="project-label">Library · Private reference</p>
          {target ? (
            <Preview target={target} {...props} reset={() => pick(undefined)} />
          ) : (
            <Projects selected={selected} select={select} items={props.queue.items} onPick={pick} />
          )}
          <Button variant="secondary" onClick={cancel}>
            Cancel
          </Button>
        </div>
        <section className="card project-panel">
          <p className="project-label">Good to know</p>
          <h2>A link, not a copy</h2>
          <p>Use the same project for separate experiments. Choose a revision or snapshot to keep an exact version.</p>
        </section>
      </div>
    </>
  );
}

type ProjectsProps = {
  items: Design[];
  selected: string;
  select: (id: string) => void;
  onPick: (target: LibraryTarget) => void;
};

function Projects(props: ProjectsProps) {
  const library = useReferenceProjects();
  if (library.isError) return <ReadFailure retry={() => void library.refetch()} />;
  if (library.isFetching || library.isPending) return <p role="status">Loading Library…</p>;
  function restart() {
    props.select("");
    void library.refetch();
  }
  return <ProjectChoices {...props} projects={library.data.projects} restart={restart} />;
}

function ProjectChoices({
  projects,
  selected,
  select,
  restart,
  ...props
}: ProjectsProps & { projects: Project[]; restart: () => void }) {
  const project = projects.find((row) => row.id === selected);
  const [kind, choose] = useState<Kind>();
  const choices = useReferenceChoices(selected, kind);
  if (!projects.length) return <p>No projects available. Save a project in Library first.</p>;
  function change(id: string) {
    choose(undefined);
    select(id);
  }
  if (denied(choices.error))
    return (
      <>
        <Banner>Reference unavailable</Banner>
        <Button variant="secondary" onClick={restart}>
          Choose another project
        </Button>
      </>
    );
  return (
    <>
      <Select label="Library project" value={selected} onChange={(event) => change(event.currentTarget.value)}>
        <option value="">Choose a project</option>
        {projects.map((row) => (
          <option key={row.id} value={row.id}>
            {row.title} · {row.id.slice(0, 8)}
          </option>
        ))}
      </Select>
      {selected && <ProjectPicker {...props} project={project} choose={choose} kind={kind} choices={choices} />}
    </>
  );
}

function Experiments({ items, projectId }: { items: Design[]; projectId: string }) {
  const count = items.filter((item) => linkedProject(item) === projectId).length;
  if (!count) return null;
  return <p>{count === 1 ? "1 design already links" : `${count} designs already link`} to this project.</p>;
}

type ChoiceQuery = ReturnType<typeof useReferenceChoices>;
type ProjectProps = Pick<ProjectsProps, "items" | "onPick"> & {
  project?: Project | undefined;
  kind?: Kind | undefined;
  choose: (kind: Kind) => void;
  choices: ChoiceQuery;
};

function ProjectPicker({ project, items, onPick, kind, choose, choices }: ProjectProps) {
  if (!project) return <Banner>This project is no longer available.</Banner>;
  const select = (kind: Kind) => {
    if (kind === "project") return onPick({ project_id: project.id });
    choose(kind);
  };
  return (
    <>
      <h2>{project.title}</h2>
      <p>{[project.creator, project.license].filter(Boolean).join(" · ")}</p>
      <Experiments items={items} projectId={project.id} />
      <Options kind={kind} select={select} />
      {kind && <Choices choices={choices} projectId={project.id} kind={kind} onPick={onPick} />}
      <a className="library-text-link" target="_blank" rel="noreferrer" href={projectAddress(project.id)}>
        View project ↗
      </a>
    </>
  );
}

function Options({ kind, select }: { kind?: Kind | undefined; select: (kind: Kind) => void }) {
  return (
    <>
      <p>Choose how specifically to link this work.</p>
      {(Object.keys(kinds) as Kind[]).map((key) => (
        <button
          className="design-choice"
          type="button"
          aria-label={kinds[key]}
          aria-pressed={kind === key}
          key={key}
          onClick={() => select(key)}
        >
          {kinds[key]}
        </button>
      ))}
    </>
  );
}

function Choices({
  choices,
  projectId,
  kind,
  onPick,
}: {
  projectId: string;
  choices: ChoiceQuery;
  kind: Kind;
  onPick: (target: LibraryTarget) => void;
}) {
  if (choices.isPending) return <p role="status">Loading choices…</p>;
  if (choices.isError) return <ReadFailure retry={() => void choices.refetch()} />;
  if (!choices.data.length) return <p role="status">No saved choices of this kind.</p>;
  return (
    <Select
      label={kinds[kind]}
      value=""
      onChange={(event) => onPick({ project_id: projectId, [`${kind}_id`]: event.currentTarget.value })}
    >
      <option value="" disabled>
        Choose {kinds[kind].toLowerCase()}
      </option>
      {choices.data.map((row) => (
        <option key={row.id} value={row.id}>
          {row.label}
        </option>
      ))}
    </Select>
  );
}
