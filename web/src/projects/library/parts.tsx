import type { UseQueryResult } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef } from "react";
import { loginPath } from "../../sign-in/flow";
import { Banner, Button } from "../../ui";
import { IMPORT_PROJECT, type ImportContext, LIBRARY } from "../location";
import { ProjectLink } from "../project-link";
import "./library.css";

export function LibraryHeading({
  title,
  focus,
  action,
  detail,
}: {
  title: string;
  focus: boolean;
  action?: ReactNode;
  detail?: string | undefined;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focus) heading.current?.focus();
  }, [focus]);
  return (
    <header className="library-heading">
      <div>
        <h2 ref={heading} tabIndex={-1}>
          {title}
        </h2>
        {detail ? <p>{detail}</p> : null}
      </div>
      {action}
    </header>
  );
}

export function ImportLink({ context }: { context?: ImportContext }) {
  return (
    <ProjectLink
      className="project-open"
      href={context ? `${IMPORT_PROJECT}?source=listing` : IMPORT_PROJECT}
      importContext={context}
    >
      {context ? "Import 3MF" : "Add to Library"}
    </ProjectLink>
  );
}

export function NoStorageLocation() {
  return (
    <Banner code="no_storage_location">
      Add a storage location in Settings → Library to enable imports.{" "}
      <a
        href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md"
        target="_blank"
        rel="noreferrer"
      >
        Set up Library
      </a>
    </Banner>
  );
}

export function LibrarySignIn() {
  const { pathname, search, hash } = window.location;
  return (
    <section className="card project-panel">
      <Banner>Library requires sign-in. Sign in again to continue.</Banner>
      <a className="project-open" href={loginPath(pathname + search + hash)}>
        Sign in
      </a>
    </section>
  );
}

export function LibraryReadFeedback({
  query,
  loading,
  failure,
  stale = failure,
}: {
  query: UseQueryResult;
  loading: string;
  failure: string;
  stale?: string;
}) {
  if (query.isPending) return <p role="status">{loading}</p>;
  if (!query.isError) return null;
  return (
    <section className="card project-panel">
      <Banner code={query.data ? "refresh_failed" : "load_failed"}>{query.data ? stale : failure}</Banner>
      <Button type="button" variant="secondary" disabled={query.isFetching} onClick={() => void query.refetch()}>
        Try again
      </Button>
    </section>
  );
}

export function BackToLibrary() {
  return (
    <ProjectLink className="library-text-link" href={LIBRARY}>
      <span aria-hidden="true">←</span> Back to Library
    </ProjectLink>
  );
}

export function ProjectMissing({ focus }: { focus: boolean }) {
  return (
    <>
      <LibraryHeading title="Project not found" focus={focus} action={<BackToLibrary />} />
      <Banner code="project_not_found">Project not found. It may no longer be available in your Library.</Banner>
    </>
  );
}
