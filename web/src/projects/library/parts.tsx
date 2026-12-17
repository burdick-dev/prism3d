import type { UseQueryResult } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef } from "react";
import { Banner, Button } from "../../ui";
import { IMPORT_PROJECT, LIBRARY } from "../location";
import { ProjectLink } from "../project-link";
import "./library.css";

export function LibraryHeading({ title, focus, action }: { title: string; focus: boolean; action?: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focus) heading.current?.focus();
  }, [focus]);
  return (
    <header className="project-result-heading">
      <h2 ref={heading} tabIndex={-1}>
        {title}
      </h2>
      {action}
    </header>
  );
}

export function ImportLink() {
  return (
    <ProjectLink className="project-open" href={IMPORT_PROJECT}>
      Import 3MF
    </ProjectLink>
  );
}

export function NoObjectStorage() {
  return (
    <Banner>
      Configure object storage for Projects to enable 3MF imports.{" "}
      <a
        href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md"
        target="_blank"
        rel="noreferrer"
      >
        Set up Projects Library
      </a>
    </Banner>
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
      <Banner>{query.data ? stale : failure}</Banner>
      <Button type="button" variant="secondary" disabled={query.isFetching} onClick={() => void query.refetch()}>
        Try again
      </Button>
    </section>
  );
}

export function BackToLibrary() {
  return (
    <ProjectLink className="project-chip" href={LIBRARY}>
      Back to Library
    </ProjectLink>
  );
}

export function ProjectMissing({ focus }: { focus: boolean }) {
  return (
    <>
      <LibraryHeading title="Project not found" focus={focus} action={<BackToLibrary />} />
      <Banner>Project not found. It may no longer be available in your Library.</Banner>
    </>
  );
}
