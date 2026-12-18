import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { Banner, Button, Select } from "../../ui";
import { LibraryReadError, type StorageLocation } from "../data/library-api";
import { type FileKind, kinds, type Policy, policyProblem, useRevisionPolicies } from "../data/revision-policies";
import { useDestination } from "../data/use-destination";
import type { PolicyTarget } from "../revision-policies";
import { PolicyFields } from "./fields";
import "./editor.css";

export default function Editor(target: PolicyTarget) {
  if ("library" in target) return <LibraryPolicies />;
  if ("locations" in target) return <SettingsPolicies locations={target.locations} />;
  return <PolicyForm projectId={target.projectId} />;
}

// Workshop Settings has no app-wide QueryClient. Projects uses its existing history and scan cache.
function SettingsPolicies({ locations }: { locations: StorageLocation[] }) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  return (
    <QueryClientProvider client={client}>
      <PolicyForm locations={locations} />
    </QueryClientProvider>
  );
}

function LibraryPolicies() {
  const { query, locations, refresh } = useDestination({});
  return (
    <>
      {query.isError && (
        <Banner>
          Could not load storage locations.{" "}
          <Button type="button" variant="secondary" onClick={refresh}>
            Retry locations
          </Button>
        </Banner>
      )}
      <PolicyForm locations={locations} />
    </>
  );
}

function useEditor(projectId?: string) {
  const [locationId, setLocation] = useState("");
  const [kind, setKind] = useState<FileKind>("source");
  const [draft, setDraft] = useState<Policy>();
  const { query, save } = useRevisionPolicies(projectId, locationId);
  const entry = query.data?.policies[kind];
  const scope = projectId ? "project" : locationId ? "location" : "workshop";
  const inherited = scope !== entry?.source;
  const policy = draft ?? entry?.policy;
  const problem = policy && policyProblem(policy);
  const status = save.error instanceof LibraryReadError ? save.error.status : undefined;
  const stale = status === 409;
  const writing = useRef(false);

  function edit(next?: Policy) {
    save.reset();
    setDraft(next);
  }

  function submit(reset: boolean) {
    if (writing.current || stale || !query.isSuccess || !policy || (reset ? inherited : problem)) return;
    writing.current = true;
    save.mutate(
      { revision: query.data.revision, kind, policy: reset ? null : policy },
      {
        onSuccess: () => setDraft(undefined),
        onSettled: () => {
          writing.current = false;
        },
      },
    );
  }

  function reload() {
    edit();
    void query.refetch();
  }

  return {
    locationId,
    setLocation,
    kind,
    setKind,
    query,
    save,
    scope,
    inherited,
    policy,
    source: entry?.source,
    problem,
    stale,
    status,
    edit,
    submit,
    reload,
  };
}

type FormProps = { projectId?: string; locations?: StorageLocation[] };
type State = ReturnType<typeof useEditor>;

function PolicyForm({ projectId, locations }: FormProps) {
  const editor = useEditor(projectId);
  const { query, save, policy, stale, submit, edit, source, inherited, scope } = editor;
  const ready = query.isSuccess && !query.isFetching;
  return (
    <form
      aria-label="Revision policies"
      className="policy-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        submit(false);
      }}
    >
      <PolicySelection editor={editor} locations={locations} />
      {ready && policy && (
        <>
          <p aria-live="polite">
            {inherited
              ? `Inherited from ${source} settings. Save to override for this ${scope}.`
              : `Set for this ${scope}. Reset to inherit all settings for this file kind.`}
          </p>
          <PolicyFields policy={policy} edit={edit} disabled={save.isPending || stale} />
          <div className="policy-actions">
            <Button type="submit" disabled={save.isPending || stale || !!editor.problem}>
              Save policy
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={save.isPending || stale || inherited}
              onClick={() => submit(true)}
            >
              Reset policy
            </Button>
          </div>
        </>
      )}
      <Feedback editor={editor} />
    </form>
  );
}

function PolicySelection({ editor, locations }: { editor: State; locations?: StorageLocation[] }) {
  const { locationId, setLocation, kind, setKind, save, stale, edit } = editor;
  return (
    <div className="policy-fields">
      {locations && (
        <Select
          label="Policy scope"
          value={locationId}
          disabled={save.isPending || stale}
          onChange={(event) => {
            edit();
            setLocation(event.currentTarget.value);
          }}
        >
          <option value="">Workshop</option>
          {locations.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </Select>
      )}
      <Select
        label="File kind"
        value={kind}
        disabled={save.isPending || stale}
        onChange={(event) => {
          edit();
          setKind(event.currentTarget.value as FileKind);
        }}
      >
        {Object.entries(kinds).map(([value, label]) => (
          <option key={value} value={value}>
            {label}
          </option>
        ))}
      </Select>
    </div>
  );
}

function Feedback({ editor }: { editor: State }) {
  const { query, save, stale, problem, status, reload } = editor;
  if (query.isFetching) return <p role="status">Loading revision policies…</p>;
  if (query.isError || stale) {
    return (
      <div className="policy-actions">
        <Banner>
          {stale
            ? "Revision policies changed. Reload to discard edits and review the latest settings."
            : "Could not load revision policies."}
        </Banner>
        <Button type="button" variant="secondary" onClick={reload}>
          Reload policies
        </Button>
      </div>
    );
  }
  if (save.isPending) return <p role="status">Saving policy…</p>;
  if (save.isSuccess) return <p role="status">{save.variables.policy ? "Policy saved." : "Policy reset."}</p>;
  if (status === 422) return <Banner>Check the policy values and try again.</Banner>;
  if (save.isError) return <Banner>Could not confirm the policy change. Try again.</Banner>;
  return problem ? <Banner>{problem}</Banner> : null;
}
