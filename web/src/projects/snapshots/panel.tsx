import { useEffect, useRef } from "react";
import { Unavailable } from "../browser/fragment";
import type { ProjectHistory } from "../data/file-api";
import type { Project } from "../data/library-api";
import { fileCount } from "../data/project-presentation";
import { LibraryReadFeedback } from "../library/parts";
import { type Detail, type Summary, useSnapshot, useSnapshots } from "./api";
import { CapturedFiles, SnapshotAction } from "./captured-files";
import { Compare } from "./compare";
import { CreateSnapshot, Release, RestoreSnapshot } from "./forms";
import "./snapshots.css";

type Props = { project: Project; history: ProjectHistory };
type PanelProps = Props & { selected: string; select: (id: string) => void };
const saved = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "medium" });

export default function Snapshots({ project, history, selected, select }: PanelProps) {
  const list = useSnapshots(project.id);
  if (!list.isSuccess) {
    return <LibraryReadFeedback query={list} loading="Loading snapshots…" failure="Snapshots are unavailable." />;
  }
  const { snapshots } = list.data;
  return (
    <div className="snapshots">
      {project.can_move && history.generation !== undefined && (
        <CreateSnapshot id={project.id} generation={history.generation} snapshots={snapshots} select={select} />
      )}
      <SnapshotList project={project} history={history} snapshots={snapshots} selected={selected} select={select} />
    </div>
  );
}

type ListProps = PanelProps & { snapshots: Summary[] };

function SnapshotList({ project, history, snapshots, selected, select }: ListProps) {
  if (!snapshots.length && !selected) return <p>No snapshots yet.</p>;
  return (
    <div className="snapshot-layout">
      <div className="snapshot-list">
        {snapshots.map((item) => (
          <SnapshotRow key={item.id} item={item} active={item.id === selected} select={select} />
        ))}
      </div>
      {selected && <Selection key={selected} project={project} history={history} id={selected} list={snapshots} />}
    </div>
  );
}

function SnapshotRow({ item, active, select }: { item: Summary; active: boolean; select: (id: string) => void }) {
  return (
    <div className="snapshot-row">
      <div className="project-chips">
        <button
          type="button"
          className="project-chip"
          aria-label={`View snapshot ${item.name}`}
          aria-pressed={active}
          onClick={() => select(item.id)}
        >
          {item.name}
        </button>
        {item.release && <span className="snapshot-release">Release</span>}
      </div>
      <p className="library-file-meta">
        {fileCount(item.file_count)} · <time dateTime={item.created_at}>{saved.format(new Date(item.created_at))}</time>
      </p>
      <p className="library-file-meta">Saved by profile: {item.created_by}</p>
    </div>
  );
}

type SelectionProps = Props & { id: string; list: Summary[] };

function Selection(props: SelectionProps) {
  if (!props.list.some((item) => item.id === props.id)) return <Unavailable kind="snapshot" />;
  return <SelectedSnapshot {...props} />;
}

function SelectedSnapshot({ project, id, list, history }: SelectionProps) {
  const query = useSnapshot(project.id, id);
  if (!query.isSuccess) {
    return <LibraryReadFeedback query={query} loading="Loading snapshot…" failure="This snapshot is unavailable." />;
  }
  return <SnapshotDetail project={project} history={history} list={list} snapshot={query.data} />;
}

function SnapshotDetail({ project, snapshot, list, history }: Props & { snapshot: Detail; list: Summary[] }) {
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    title.current?.focus();
  }, []);
  return (
    <div className="card library-file">
      <h4 className="library-subtitle" id={`snapshot-${snapshot.id}`} tabIndex={-1} ref={title}>
        {snapshot.name}
      </h4>
      {snapshot.description && <p className="snapshot-notes">{snapshot.description}</p>}
      {project.can_move && (
        <>
          {!snapshot.release && <Release snapshot={snapshot} />}
          <SnapshotAction snapshot={snapshot} action="restore">
            <RestoreSnapshot project={project} snapshot={snapshot} />
          </SnapshotAction>
        </>
      )}
      <Compare snapshot={snapshot} history={history} list={list} />
      <CapturedFiles snapshot={snapshot} />
    </div>
  );
}
