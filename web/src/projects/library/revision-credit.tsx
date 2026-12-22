import type { Attribution, FileRevision } from "../data/file-api";
import type { Project } from "../data/library-api";
import { projectSource } from "../data/project-presentation";
import { projectAddress } from "../location";
import "./revision-credit.css";

export function InitialCredit({ project }: { project: Project }) {
  return (
    <>
      {project.license && (
        <dl className="library-license">
          <dt className="project-label">License</dt>
          <dd>{project.license}</dd>
        </dl>
      )}
      <p className="library-file-meta">Credit, source and license here refer only to the initial save.</p>
    </>
  );
}

const fields = [
  ["creator", "Creator"],
  ["profile_author", "Profile author"],
  ["license", "License"],
  ["license_url", "License URL"],
  ["source_url", "Source"],
] as const;

function Claim({ value }: { value?: string | null | undefined }) {
  return (
    <td>
      <bdi>{value?.trim() || "Unknown"}</bdi>
    </td>
  );
}

export function RevisionOrigin({ revision, label }: { revision: FileRevision; label: string }) {
  const source = revision.source_revision;
  return (
    <>
      {source && (
        <a
          className="library-text-link"
          href={`${projectAddress(source.project_id)}#revision-${encodeURIComponent(source.revision_id)}`}
        >
          View source revision
        </a>
      )}
      <RevisionCredit attribution={revision.attribution} label={label} />
    </>
  );
}

function CreditRecord({ attribution }: { attribution: Attribution }) {
  const { method, acquired_at, user, embedded } = attribution;
  const source = projectSource(user.source_url ?? null);
  return (
    <>
      <p>
        Acquired: <bdi>{method}</bdi> · <time dateTime={acquired_at}>{acquired_at}</time>
      </p>
      {embedded.profile_title && <p>Embedded profile: {embedded.profile_title}</p>}
      <table>
        <thead>
          <tr>
            <th scope="col">Attribution</th>
            <th scope="col">User supplied</th>
            <th scope="col">Embedded</th>
          </tr>
        </thead>
        <tbody>
          {fields.map(([key, title]) => (
            <tr key={key}>
              <th scope="row">{title}</th>
              <Claim value={user[key]} />
              <Claim value={embedded[key]} />
            </tr>
          ))}
        </tbody>
      </table>
      {source.href && (
        <p>
          <a className="library-text-link" href={source.href} target="_blank" rel="noreferrer">
            Open listing on {source.name} <span aria-hidden="true">↗</span>
          </a>{" "}
          to check for updates, credit the creator or post a make.
        </p>
      )}
    </>
  );
}

export function RevisionCredit({ attribution, label }: { attribution?: Attribution | undefined; label: string }) {
  if (!attribution) return <p className="library-file-meta">Attribution unknown</p>;
  const sources = attribution.source_credits;
  return (
    <details className="revision-credit" aria-label={`Credit for ${label}`}>
      <summary aria-label={`Attribution for ${label}`}>Attribution</summary>
      <CreditRecord attribution={attribution} />
      {sources?.length ? (
        <details>
          <summary>Source credits ({sources.length})</summary>
          {sources.map((credit) => (
            <CreditRecord key={JSON.stringify(credit)} attribution={credit} />
          ))}
        </details>
      ) : null}
    </details>
  );
}
