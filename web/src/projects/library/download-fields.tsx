import { Field } from "../../ui";
import { useDownloadMatches } from "../data/download-matches";
import type { FileRevision, ProjectHistory } from "../data/file-api";

type Props = {
  file?: File;
  setFile: (file?: File) => void;
  fileError?: string;
  listing: string;
  setListing: (value: string) => void;
  urlError?: string;
  history?: ProjectHistory;
  parent?: FileRevision;
  disabled: boolean;
  hint: string;
};

export function DownloadFields(props: Props) {
  const { history, parent, disabled, file, listing, fileError, urlError } = props;
  const source = urlError ? "" : listing.trim();
  const { matches, unavailable } = useDownloadMatches(history, fileError ? undefined : file, source);
  function choose(next?: File) {
    if (file) props.setListing("");
    props.setFile(next);
  }

  return (
    <>
      <Field
        type="file"
        label="Project file"
        hint={props.hint}
        required
        disabled={disabled}
        aria-invalid={!!fileError}
        onChange={(event) => choose(event.currentTarget.files?.[0])}
      />
      <Field
        type="url"
        label="Listing URL (optional)"
        hint="Use a public link, not a private download URL. Project members can see it. Check permission before saving."
        disabled={disabled}
        value={listing}
        aria-invalid={!!urlError}
        onChange={(event) => props.setListing(event.currentTarget.value)}
      />
      <div aria-live="polite" className="download-comparison">
        {unavailable && <p>Could not compare file contents on this device.</p>}
        {matches.length > 0 && (
          <fieldset aria-label="Matching saves">
            <legend>Matching saves</legend>
            <ul>
              {matches.map(({ revision, label, why }) => (
                <li key={revision.id}>
                  <bdi>{label}</bdi>
                  {revision.attribution?.embedded.profile_title && (
                    <bdi> · {revision.attribution.embedded.profile_title}</bdi>
                  )}
                  <div>
                    {why.join(" · ")}
                    {revision.id === parent?.id && " · Chosen parent"}
                  </div>
                </li>
              ))}
            </ul>
            <p>
              {parent
                ? "This creates a revision from the chosen parent. For a separate profile, cancel and use Add file."
                : "This will create a separate file, even if the contents match."}
            </p>
          </fieldset>
        )}
      </div>
    </>
  );
}
