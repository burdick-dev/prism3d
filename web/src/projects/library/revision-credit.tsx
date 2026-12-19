import type { RevisionRights } from "../data/file-api";
import type { Project } from "../data/library-api";
import { projectSource } from "../data/project-presentation";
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

function Claim({ value }: { value?: string | null }) {
  return (
    <td>
      <bdi>{value?.trim() || "Unknown"}</bdi>
    </td>
  );
}

function Attribution({ attribution }: Pick<RevisionRights, "attribution">) {
  if (!attribution) return <p>Attribution unknown</p>;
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

const uses = [
  ["managed_storage", "Managed storage"],
  ["editable_copy", "Editable copy"],
  ["zip_export", "ZIP export"],
  ["remix", "Remix"],
  ["restore", "Restore"],
] as const;

function Permissions({ permissions }: Pick<RevisionRights, "permissions">) {
  if (!permissions) return <p>Permissions unreviewed</p>;
  return (
    <>
      <strong>Basis: {permissions.basis === "own_design" ? "Own design" : "Permission"}</strong>
      {permissions.in_scope === false && <p>The recorded permissions do not cover this location or audience.</p>}
      <ul>
        {uses.map(([key, title]) => (
          <li key={key}>
            {title}: {permissions.uses[key] ?? "unknown"}
          </li>
        ))}
      </ul>
    </>
  );
}

export function RevisionCredit({ revision, label }: { revision: RevisionRights; label: string }) {
  const { attribution, permissions } = revision;
  if (!attribution && !permissions) {
    return <p className="library-file-meta">Attribution unknown · Permissions unreviewed</p>;
  }
  return (
    <details className="revision-credit" aria-label={`Attribution and permissions for ${label}`}>
      <summary aria-label={`Attribution and permissions for ${label}`}>Attribution and permissions</summary>
      <Attribution attribution={attribution} />
      <Permissions permissions={permissions} />
    </details>
  );
}
