import { useContext } from "react";
import { Banner, Button } from "../../ui";
import type { ResolvedReference } from "../data/design-references";
import { ReferenceVisit } from "../data/use-references";
import { useReturnFocus } from "../location";
import { ProjectLink } from "../project-link";

export function Selection({ value }: { value: ResolvedReference }) {
  return (
    <section className="design-fact" aria-label="Selection">
      <span>{value.label}</span>
      <p>{value.selection}</p>
    </section>
  );
}

export function OpenProject({ value, id }: { value: ResolvedReference; id: string }) {
  const { point } = useContext(ReferenceVisit);
  const trigger = `design:${id}`;
  useReturnFocus(point?.trigger === trigger ? point : undefined, true);
  return (
    <ProjectLink className="project-open" href={value.href} returnKey={trigger}>
      Open project
    </ProjectLink>
  );
}

export function ReadFailure({ retry }: { retry: () => void }) {
  return (
    <>
      <Banner>Could not check this Library reference.</Banner>
      <Button variant="secondary" onClick={retry}>
        Try again
      </Button>
    </>
  );
}
