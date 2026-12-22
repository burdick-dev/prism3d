import { settingsPath } from "../settings/paths";
import { Button } from "../ui";

export const searchSettings = `${settingsPath("projects")}#discover-default-provider`;

export function ProviderSetup({
  name,
  isDefault,
  switchProvider,
}: {
  name: string;
  isDefault: boolean;
  switchProvider?: (() => void) | undefined;
}) {
  return (
    <section className="project-panel">
      <div role="alert">
        <h2>{isDefault ? "Your default provider can’t be used" : `${name} can’t be used`}</h2>
        <p>
          Setup needed. {isDefault ? `${name} is your default, but its` : "Its"} saved connection can’t be used. Nothing
          else is searched in its place. Your query and sites are kept.
        </p>
      </div>
      <div className="project-chips">
        <a className="project-chip" href={searchSettings}>
          Open search settings
        </a>
        {switchProvider && (
          <Button type="button" className="project-chip" onClick={switchProvider}>
            Switch provider
          </Button>
        )}
      </div>
    </section>
  );
}
