import { Field } from "../../ui";
import { useDownloadMatches } from "../data/download-matches";
import type { FileRevision, ProjectHistory } from "../data/file-api";
import type { Problem } from "../data/import-file";

type Props = {
  file?: File | undefined;
  setFile: (file?: File) => void;
  fileError?: Problem | null | undefined;
  listing: string;
  setListing: (value: string) => void;
  urlError?: Problem | undefined;
  history?: ProjectHistory | undefined;
  parent?: FileRevision | undefined;
  disabled: boolean;
  hint: string;
};

export function DownloadFields(props: Props) {
  const { history, parent, disabled, file, listing, fileError, urlError } = props;
  const source = urlError ? "" : listing.trim();
  const comparison = useDownloadMatches(history, fileError ? undefined : file, source);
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
        hint="Use a public link, not a private download URL. Project members can see it."
        disabled={disabled}
        value={listing}
        aria-invalid={!!urlError}
        onChange={(event) => props.setListing(event.currentTarget.value)}
      />
      <Comparison {...comparison} parentId={parent?.id} />
    </>
  );
}

type ComparisonProps = ReturnType<typeof useDownloadMatches> & { parentId?: string | undefined };

function Comparison({ matches, unavailable, parentId }: ComparisonProps) {
  return (
    <div aria-live="polite" className="download-comparison">
      {unavailable && <p>Could not compare file contents on this device.</p>}
      {matches.length > 0 && (
        <fieldset aria-label="Matching saves">
          <legend>Matching saves</legend>
          <ul>
            {matches.map((match) => (
              <Match key={match.id} match={match} chosen={match.id === parentId} />
            ))}
          </ul>
          <p>
            {parentId
              ? "This creates a revision from the chosen parent. For a separate profile, cancel and use Add file."
              : "This will create a separate file, even if the contents match."}
          </p>
        </fieldset>
      )}
    </div>
  );
}

function Match({ match, chosen }: { match: ComparisonProps["matches"][number]; chosen: boolean }) {
  return (
    <li>
      <bdi>{match.label}</bdi>
      {match.profile && <bdi> · {match.profile}</bdi>}
      <div>
        {match.why.join(" · ")}
        {chosen && " · Chosen parent"}
      </div>
    </li>
  );
}
