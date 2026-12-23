import { settingsPath } from "../settings/paths";
import { Button } from "../ui";
import type { SearxngSetupIssue } from "./data/searxng";
import type { DiscoverMatches } from "./data/use-discover";

type Switch = { switchProvider?: (() => void) | undefined };

export function SearxngSetup({ issue, switchProvider }: Switch & { issue: SearxngSetupIssue }) {
  const missing = issue === "searxng_engines_missing";
  return (
    <section className="project-panel">
      <div role="alert">
        <h2>{missing ? "Review your search engines" : "Choose search engines to start"}</h2>
        <p>
          {missing
            ? "One or more saved search engines are no longer available. Review your selection before searching."
            : "Built-in search is installed but you haven’t chosen which engines it uses."}{" "}
          Your query and sites are kept.
        </p>
      </div>
      <div className="project-chips">
        <a className="project-chip" href={`${settingsPath("projects")}#searxng-engines`}>
          {missing ? "Review search engines" : "Choose search engines"}
        </a>
        <SwitchProvider switchProvider={switchProvider} />
      </div>
    </section>
  );
}

export function SearxngChanged({
  matches,
  restart,
  switchProvider,
}: Switch & { matches?: DiscoverMatches | undefined; restart: () => void }) {
  const engines = matches?.searxng_engines;
  const earlier = engines?.length
    ? ` These results are from a search using ${engines.join(", ")}, so no more are added to them.`
    : " Your earlier results are still here.";
  return (
    <div className="project-panel">
      <p role="alert" data-error="searxng_engines_changed" data-engines={engines?.join(", ")}>
        Your search engines changed.
        {matches && earlier}
      </p>
      <div className="project-chips">
        <Button type="button" className="project-chip" onClick={restart}>
          Search again
        </Button>
        <SwitchProvider switchProvider={switchProvider} />
      </div>
    </div>
  );
}

function SwitchProvider({ switchProvider }: Switch) {
  if (!switchProvider) return null;
  return (
    <Button type="button" className="project-chip" onClick={switchProvider}>
      Switch provider
    </Button>
  );
}

export function partialDetails(partial: boolean, failed?: string[]) {
  if (!partial) return;
  return failed?.length
    ? `Did not answer: ${failed.join(", ")}. Results may be incomplete. Your saved engines are unchanged.`
    : "Some engines did not answer, so results may be incomplete.";
}
