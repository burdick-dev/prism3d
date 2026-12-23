import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { Banner, Button, Select } from "../../../../ui";
import type { StorageLocation } from "../../storage/requests";
import {
  type FileKind,
  hasChoice,
  kinds,
  type Policy,
  PolicyRequestError,
  type PolicyTarget,
  policyProblem,
  useRevisionPolicies,
} from "./data";
import { PolicyFields } from "./fields";
import { PolicyScope, usePolicyScope } from "./scope";
import "./editor.css";

export function Editor({ locations }: { locations: StorageLocation[] }) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  return (
    <QueryClientProvider client={client}>
      <PolicyForm locations={locations} />
    </QueryClientProvider>
  );
}

function useEditor(target: PolicyTarget | null) {
  const [kind, setKind] = useState<FileKind>("source");
  const [draft, setDraft] = useState<Policy>();
  const { query, save } = useRevisionPolicies(target);
  const entry = query.data?.policies[kind];
  const scope = target?.scope;
  const inherited = scope !== entry?.source;
  const policy = draft ?? entry?.policy;
  const problem = policyProblem(policy);
  const status = save.error instanceof PolicyRequestError ? save.error.status : undefined;
  const stale = status === 409;
  const controls = policyControls(save.isPending || stale, inherited, problem);
  const writing = useRef(false);

  function edit(next?: Policy) {
    save.reset();
    setDraft(next);
  }

  function submit(next: Policy | null, disabled: boolean) {
    if (writing.current || !query.isSuccess) return;
    if (disabled) return;
    writing.current = true;
    save.mutate(
      { revision: query.data.revision, kind, policy: next },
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
    ...controls,
    edit,
    savePolicy: (next: Policy) => submit(next, controls.saveDisabled),
    resetPolicy: () => submit(null, controls.resetDisabled),
    reload,
  };
}

function policyControls(disabled: boolean, inherited: boolean, problem?: object) {
  return { disabled, saveDisabled: disabled || !!problem, resetDisabled: disabled || inherited };
}

type State = ReturnType<typeof useEditor>;

function editablePolicy({ query, policy }: State) {
  if (!query.isSuccess || query.isFetching) return;
  return policy;
}

function PolicyForm({ locations }: { locations: StorageLocation[] }) {
  const selection = usePolicyScope();
  const editor = useEditor(selection.target);
  const policy = editablePolicy(editor);
  return (
    <form
      aria-label="Revision policies"
      className="policy-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (policy) editor.savePolicy(policy);
      }}
    >
      <div className="policy-fields">
        <PolicyScope selection={selection} locations={locations} disabled={editor.disabled} clearDraft={editor.edit} />
        <FileKindSelection editor={editor} />
      </div>
      {selection.target && <SelectedPolicy policy={policy} editor={editor} />}
    </form>
  );
}

function SelectedPolicy({ policy, editor }: { policy?: Policy | undefined; editor: State }) {
  return (
    <>
      {policy && <RuleEditor policy={policy} editor={editor} />}
      <Feedback editor={editor} />
    </>
  );
}

function RuleEditor({ policy, editor }: { policy: Policy; editor: State }) {
  const { inherited, source, scope, edit, resetPolicy, disabled, saveDisabled, resetDisabled } = editor;
  // The policy response identifies the source tier, not the project's location name.
  const sourceName = source === "location" ? "this project's current storage location" : `${source} settings`;
  return (
    <>
      <p aria-live="polite">
        {inherited
          ? `Inherited from ${sourceName}. Save to override for this ${scope}.`
          : `Set for this ${scope}. Reset to inherit all settings for this file kind.`}
      </p>
      <PolicyFields policy={policy} edit={edit} disabled={disabled} />
      <div className="policy-actions">
        <Button type="submit" disabled={saveDisabled}>
          Save policy
        </Button>
        <Button type="button" variant="secondary" disabled={resetDisabled} onClick={resetPolicy}>
          Reset policy
        </Button>
      </div>
    </>
  );
}

function FileKindSelection({ editor }: { editor: State }) {
  const { kind, setKind, edit, scope, disabled } = editor;
  return (
    <Select
      label="File kind"
      value={kind}
      disabled={!scope || disabled}
      onChange={(event) => {
        const next = event.currentTarget.value;
        if (!hasChoice(kinds, next)) return;
        edit();
        setKind(next);
      }}
    >
      {Object.entries(kinds).map(([value, label]) => (
        <option key={value} value={value}>
          {label}
        </option>
      ))}
    </Select>
  );
}

function Feedback({ editor }: { editor: State }) {
  const { query, stale, reload } = editor;
  if (query.isFetching) return <p role="status">Loading revision policies…</p>;
  if (query.isError || stale) return <ReloadPolicies stale={stale} reload={reload} />;
  return <SaveFeedback {...editor} />;
}

function ReloadPolicies({ stale, reload }: Pick<State, "stale" | "reload">) {
  return (
    <div className="policy-actions">
      <Banner code={stale ? "stale" : "load_failed"}>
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

function SaveFeedback({ save, status, problem }: Pick<State, "save" | "status" | "problem">) {
  if (save.isPending)
    return (
      <p role="status" data-state="saving">
        Saving policy…
      </p>
    );
  if (save.isSuccess) return <p role="status">{save.variables.policy ? "Policy saved." : "Policy reset."}</p>;
  return <SaveProblem error={save.isError} status={status} problem={problem} />;
}

function SaveProblem({ error, status, problem }: Pick<State, "status" | "problem"> & { error: boolean }) {
  if (status === 422) return <Banner code="invalid">Check the policy values and try again.</Banner>;
  if (error) return <Banner code="unconfirmed">Could not confirm the policy change. Try again.</Banner>;
  return problem ? <Banner code={problem.code}>{problem.message}</Banner> : null;
}
