import { type ReactNode, useEffect, useRef } from "react";
import { UPLOADS, WORKSPACE } from "../location";
import { ProjectLink } from "../project-link";
import "../workspace.css";
import "./uploads.css";

export function UploadPage({ title, focus, children }: { title: string; focus?: boolean; children: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  // Follow the title too, so opening the confirmation is announced.
  useEffect(() => {
    if (focus) heading.current?.focus();
  }, [focus, title]);
  const list = title === "Your print uploads";
  return (
    <div className="design-workspace">
      <nav aria-label="Breadcrumb" className="upload-trail project-label">
        <ProjectLink href={WORKSPACE}>Workspace</ProjectLink>
        <span aria-hidden="true">/</span>
        <ProjectLink href={UPLOADS} aria-current={list ? "page" : undefined}>
          Print uploads
        </ProjectLink>
      </nav>
      <h1 ref={heading} tabIndex={-1}>
        {title}
      </h1>
      <div className="workspace-panels">{children}</div>
    </div>
  );
}

export function Aside({ title, children }: { title: string; children: ReactNode }) {
  return (
    <aside className="card project-panel" aria-label={title}>
      <h2>{title}</h2>
      <p>{children}</p>
    </aside>
  );
}
