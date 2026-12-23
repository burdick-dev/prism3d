import type { ReactNode } from "react";
import { settingsPath } from "../../settings/paths";
import type { AiFailure } from "../data/ai-reading";
import type { FileKind } from "../data/invoice";
import { catalogAddress, mySpoolsAddress } from "../data/remembered-search";
import { Link } from "../link";
import type { AiOutcome } from "./ai-flow";
import { AiCard, type Card, ContextCard, fileLabels } from "./ai-screens";
import { Columns } from "./intake";

export type FailedActions = { onAgain: () => void; onRetry: () => void };

const Cancel = () => (
  <Link className="text-link" href={mySpoolsAddress()}>
    Cancel import
  </Link>
);
const AnotherFile = ({ onAgain }: FailedActions) => (
  <button type="button" className="text-link" onClick={onAgain}>
    Choose another file
  </button>
);
const AnotherModel = ({ primary }: { primary?: boolean }) => (
  <a className={primary ? "pill secondary" : "text-link"} href={settingsPath("filament")}>
    Choose another model
  </a>
);

/** A failed step: its page title, its card, and its context card. */
export type FailedScreen = { heading: string; card: Card; context: [string, ReactNode] };

const WHY_BOTH =
  "The backup model is tried automatically when the preferred model fails. Both were tried here, and each reason is shown. Choose a different model, or try again later. Your choices are kept.";
const NOT_SENT = "Nothing was imported, and the file was not sent anywhere else.";

function refused(file: FileKind): FailedScreen {
  const photo = file === "image";
  return {
    heading: `This model could not read the ${photo ? "photo" : "file"}`,
    card: {
      title: fileLabels[file],
      sub: "Preferred model · No backup",
      notice: photo
        ? "Your model did not accept the image, so this photo was not read. Nothing was imported. Choose a different model and try again."
        : "Your model did not accept the file, so it was not read. Nothing was imported. Choose a different model and try again.",
      actions: null,
      code: "file_refused",
    },
    context: [
      "Why this happened",
      "The list includes every model a provider offers, without checking in advance what each can do. Your choice is saved in Filament settings, under Invoice reading.",
    ],
  };
}

/** The card for one failed model: `own` says why, or else the provider's own words do. */
function oneCard(file: FileKind, failure: AiFailure, own: string | null): Card {
  const notice = (
    <>
      {own ?? <span>{failure.error}</span>}
      {own ? " " : " This file could not be read. "}
      {NOT_SENT}
    </>
  );
  return { title: fileLabels[file], sub: "Preferred model · No backup", notice, actions: null, code: failure.code };
}

function keyed(file: FileKind, failure: AiFailure): FailedScreen {
  const why =
    failure.code === "key_refused" ? "Your provider refused the saved key, so this file could not be read." : null;
  return {
    heading: "This invoice could not be read",
    card: oneCard(file, failure, why),
    context: [
      "What to do",
      "Fix the connection in Settings → General → AI providers, then choose the file again. Your model choice is kept.",
    ],
  };
}

function unreached(file: FileKind, failure: AiFailure): FailedScreen {
  const why = failure.code === "unreachable" ? "Could not reach your provider, so this file could not be read." : null;
  return {
    heading: "This invoice could not be read",
    card: oneCard(file, failure, why),
    context: [
      "What to do",
      "Try again in a moment, or choose a different model in Settings → Filament. Your model choice is kept.",
    ],
  };
}

const KEY_CODES = ["key_refused", "sign_in_again", "plan_not_shared", "no_settings_key"];

/** One model failed and no backup was left: what to do depends on why. */
function oneFailed(file: FileKind, failure: AiFailure, actions: FailedActions): FailedScreen {
  if (failure.code === "file_refused") return withActions(refused(file), [<AnotherModel key="m" primary />]);
  if (KEY_CODES.includes(failure.code)) {
    const manage = (
      <a key="p" className="pill secondary" href={settingsPath("providers")}>
        Manage provider
      </a>
    );
    return withActions(keyed(file, failure), [manage, <AnotherFile key="f" {...actions} />]);
  }
  const retry = (
    <button key="r" type="button" className="pill secondary" onClick={actions.onRetry}>
      Try again
    </button>
  );
  return withActions(unreached(file, failure), [retry, <AnotherModel key="m" />]);
}

function withActions(screen: FailedScreen, first: ReactNode[]): FailedScreen {
  return { ...screen, card: { ...screen.card, actions: [...first, <Cancel key="c" />] } };
}

function bothFailed(file: FileKind, preferred: AiFailure, backup: AiFailure): FailedScreen {
  const notice = (
    <>
      Your preferred model failed: <span>{preferred.error}</span>
      <br />
      Your backup model failed: <span>{backup.error}</span>
      <br />
      Nothing was imported.
    </>
  );
  const code = `${preferred.code} ${backup.code}`;
  const card = { title: fileLabels[file], sub: "Preferred and backup models", notice, actions: null, code };
  return withActions(
    { heading: "Neither model could read this invoice", card, context: ["Why this happened", WHY_BOTH] },
    [<AnotherModel key="m" primary />],
  );
}

function noProvider(actions: FailedActions): FailedScreen {
  return {
    heading: "A provider is needed",
    card: {
      title: "No file sent to AI",
      notice:
        "This document needs an AI reader. Bambu Lab and Prusa invoices and order emails can be read without AI. Photos always require an image-capable model.",
      actions: (
        <>
          <a className="pill primary" href={settingsPath("providers")}>
            Connect a provider
          </a>
          <button type="button" className="pill secondary" onClick={actions.onAgain}>
            Choose another file
          </button>
        </>
      ),
    },
    context: [
      "Optional",
      <>
        You can always enter a spool by hand. Leaving for Settings discards this file; choose it again afterwards.{" "}
        <Link className="text-link" href={catalogAddress()}>
          Add a spool
        </Link>
      </>,
    ],
  };
}

function noModel(file: FileKind, actions: FailedActions): FailedScreen {
  const notice =
    "This file needs an AI reader, and you have not chosen a model for reading invoices yet. Nothing was sent.";
  const buttons = [
    <a key="m" className="pill secondary" href={settingsPath("filament")}>
      Choose a model
    </a>,
    <AnotherFile key="f" {...actions} />,
    <Link key="s" className="text-link" href={catalogAddress()}>
      Add a spool
    </Link>,
  ];
  return {
    heading: "Choose a model to read this invoice",
    card: { title: fileLabels[file], sub: "No model chosen", notice, actions: buttons },
    context: [
      "Optional",
      "Bambu Lab and Prusa invoices and order emails are read without AI. You can always add a spool by hand. Leaving for Settings discards this file; choose it again afterwards.",
    ],
  };
}

function nothing(code: "no_purchase" | "no_items", actions: FailedActions): FailedScreen {
  const purchase = code === "no_purchase";
  const again = (
    <button key="f" type="button" className="pill secondary" onClick={actions.onAgain}>
      Choose another file
    </button>
  );
  const spool = (
    <Link key="s" className="text-link" href={catalogAddress()}>
      Add a spool
    </Link>
  );
  const card = {
    title: purchase ? "No purchase found" : "No items found",
    sub: "Read with AI",
    notice: purchase
      ? "AI read this file but found no purchase in it. Choose a document that lists the items you bought. Nothing was imported."
      : "AI found an order but no item lines it could read. Choose a clearer file, or add the spools by hand. Nothing was imported.",
    actions: null,
  };
  const screen = {
    heading: "Nothing to import",
    card,
    context: ["Nothing saved", "The file is never saved or logged."],
  };
  return withActions(screen as FailedScreen, purchase ? [again] : [again, spool]);
}

/** The screen for `outcome`. */
export function failedScreen(file: FileKind, outcome: AiOutcome, actions: FailedActions): FailedScreen {
  switch (outcome.kind) {
    case "no_provider":
      return noProvider(actions);
    case "no_model":
      return noModel(file, actions);
    case "nothing":
      return nothing(outcome.code, actions);
    case "one":
      return oneFailed(file, outcome.failure, actions);
    default:
      return bothFailed(file, outcome.preferred, outcome.backup);
  }
}

/** A failed AI reading (Figma 898:54802, 972:56198, 1034:36879–1034:36991). */
export function AiFailed({ screen }: { screen: FailedScreen }) {
  const [title, text] = screen.context;
  return (
    <Columns
      main={<AiCard {...screen.card} />}
      context={
        <ContextCard id="invoice-ai-context" title={title}>
          {text}
        </ContextCard>
      }
    />
  );
}
