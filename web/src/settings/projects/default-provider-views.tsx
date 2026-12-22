import { useId } from "react";
import { Button } from "../../ui";
import type { ProviderOption } from "./default-provider-options";

export function DefaultProviderPicker({
  draft,
  choose,
  options,
  current,
  busy,
  saving,
  title,
  save,
  cancel,
}: {
  draft: string | null;
  choose: (id: string | null) => void;
  options: ProviderOption[];
  current?: ProviderOption | undefined;
  busy: boolean;
  saving: boolean;
  title: string;
  save: () => void;
  cancel: () => void;
}) {
  const group = useId();
  const canSave = !busy && draft !== (current?.id ?? null) && (draft === null || options.some(isChosen));
  function isChosen(option: ProviderOption) {
    return option.id === draft && option.usable;
  }
  return (
    <form
      className="default-provider-picker"
      aria-busy={saving}
      onSubmit={(event) => {
        event.preventDefault();
        if (canSave) save();
      }}
    >
      <p className="quiet">
        Discover opens with the provider you choose here. Only providers you can use right now can be chosen. Saving
        sends no search, and switching provider in Discover still lasts for that visit only.
      </p>
      <fieldset aria-labelledby={title} disabled={saving}>
        <ProviderRadio
          group={group}
          option={{
            id: "",
            name: "No default",
            usable: true,
            detail: "Discover opens with the first provider you can use",
          }}
          checked={draft === null}
          choose={() => choose(null)}
        />
        {options.map((option) => (
          <ProviderRadio
            key={option.id}
            group={group}
            option={option}
            checked={draft === option.id}
            current={current?.id === option.id}
            choose={() => choose(option.id)}
          />
        ))}
      </fieldset>
      <p className="quiet">Providers that are not set up or cannot be used are shown but cannot be chosen.</p>
      <div className="default-provider-actions">
        <Button type="submit" variant="secondary" disabled={!canSave}>
          {saving ? "Saving…" : "Save"}
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

function ProviderRadio({
  group,
  option,
  checked,
  current,
  choose,
}: {
  group: string;
  option: ProviderOption;
  checked: boolean;
  current?: boolean;
  choose: () => void;
}) {
  const name = useId();
  const detail = useId();
  return (
    <label data-unavailable={!option.usable}>
      <input
        type="radio"
        name={group}
        value={option.id}
        checked={checked}
        disabled={!option.usable}
        aria-labelledby={name}
        aria-describedby={detail}
        onChange={choose}
      />
      <span>
        <span id={name}>{option.name}</span>
        <span id={detail}>
          {" · "}
          {option.detail}
          {current && " · Current"}
        </span>
      </span>
    </label>
  );
}

type SummaryProps = {
  current?: ProviderOption | undefined;
  first?: ProviderOption | undefined;
  saved: boolean;
  busy: boolean;
  saving: boolean;
  change: () => void;
  clear: () => void;
  manage?: { label: string; open: () => void } | undefined;
  back: () => void;
};

export function DefaultProviderSummary({ current, first, saved, ...actions }: SummaryProps) {
  const { status, tone, detail } = summaryStatus(current, first);
  return (
    <>
      <p className="quiet">
        Discover opens with this provider on each new visit. Switching provider in Discover lasts for that visit only.
        The choice is yours alone. Saving or clearing it sends no search.
      </p>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd>
          <span className={tone}>{status}</span>
          {saved && current && <small className="quiet">Saved just now</small>}
        </dd>
        <dt>Default for Discover</dt>
        <dd>{current?.name ?? "None"}</dd>
      </dl>
      <SummaryFeedback current={current} saved={saved} detail={detail} tone={tone} />
      <SummaryActions {...actions} current={current} first={first} />
    </>
  );
}

function SummaryFeedback({
  current,
  saved,
  detail,
  tone,
}: Pick<SummaryProps, "current" | "saved"> & { detail: string; tone?: string | undefined }) {
  if (saved && current?.usable) {
    return (
      <p className="quiet" role="status">
        Saved. Your next Discover visit opens with {current.name}. Nothing was searched, and results already on screen
        stay as they are.
      </p>
    );
  }
  return <p className={tone === "check-failed" ? "default-provider-unavailable" : "quiet"}>{detail}</p>;
}

function SummaryActions({ current, first, busy, saving, change, clear, manage, back }: Omit<SummaryProps, "saved">) {
  return (
    <div className="default-provider-actions">
      {manage && (
        <Button type="button" variant="secondary" disabled={busy} onClick={manage.open}>
          {manage.label}
        </Button>
      )}
      {(current || first) && (
        <Button type="button" variant="secondary" disabled={busy} onClick={change}>
          {current ? "Change default" : "Choose default"}
        </Button>
      )}
      {current && (
        <Button type="button" variant="secondary" disabled={busy} onClick={clear}>
          {saving ? "Saving…" : "Clear default"}
        </Button>
      )}
      <Button type="button" variant="secondary" disabled={busy} onClick={back}>
        Back to Search providers
      </Button>
    </div>
  );
}

function summaryStatus(current?: ProviderOption, first?: ProviderOption) {
  if (current?.usable) return { status: "Ready", detail: `${current.name} is your default for Discover.` };
  if (current) {
    return {
      status: "Unavailable",
      tone: "check-failed",
      detail: `${current.name} is no longer available for Discover. Discover does not switch to another provider for you. Fix the connection, choose another default, or clear it.`,
    };
  }
  return {
    status: first ? "No default" : "No provider you can use",
    tone: "check-pending",
    detail: first
      ? `Discover opens with the first provider you can use, which is ${first.name} right now.`
      : "Set up built-in search engines or connect a hosted provider in Search providers, then choose a default.",
  };
}
