import { useId, useRef, useState } from "react";
import { defaultOverlay, type OverlayOptions } from "../../overlays/options";
import { Banner, Button } from "../../ui";
import type { Printer } from "../../workshop/data/printers";
import { usePrinters } from "../../workshop/data/use-printers";
import { ScopeBadge } from "../heading";
import { settingsPath } from "../paths";
import { Appearance, SharedDetails, Source } from "./controls";
import { BrowserSource, CreateLink, type IssuedLink } from "./link";
import { Preview } from "./preview";
import { OverlayTokens } from "./tokens";
import "./streaming-overlays.css";

export function StreamingOverlays() {
  const { printers, error, reload } = usePrinters();
  const [tokens, setTokens] = useState(false);
  const [options, setOptions] = useState(defaultOverlay);
  const [source, setSource] = useState("");
  const id = useId();
  const printer = printers?.find(({ id }) => id === source) ?? printers?.[0];
  function reset() {
    setSource("");
    setOptions(defaultOverlay);
    setTokens(false);
  }
  return (
    <div className="streaming-overlays">
      <p className="overlay-path">
        Settings <span>/</span> <a href={settingsPath("printers")}>Printers</a>
      </p>
      <header className="settings-heading-row">
        <h1>Streaming overlays</h1>
        <ScopeBadge scope="Workshop" />
      </header>
      <Tabs id={id} tokens={tokens} change={setTokens} reset={reset} />
      {error && (
        <div className="overlay-failure">
          <Banner>{error} Any printers shown may be out of date.</Banner>
          <Button type="button" variant="secondary" onClick={() => void reload()}>
            Try again
          </Button>
        </div>
      )}
      <div id={id} role="tabpanel" aria-labelledby={`${id}-${tokens}`}>
        {tokens ? (
          <OverlayTokens printers={printers ?? []} />
        ) : printer && printers ? (
          <Builder
            key={printer.id}
            printer={printer}
            printers={printers}
            select={setSource}
            options={options}
            change={(patch) => setOptions((current) => ({ ...current, ...patch }))}
          />
        ) : !error ? (
          <p role="status">{printers ? "Add a printer to create an overlay." : "Loading printers…"}</p>
        ) : null}
      </div>
    </div>
  );
}

type TabsProps = { id: string; tokens: boolean; change: (tokens: boolean) => void; reset: () => void };

function Tabs({ id, tokens, change, reset }: TabsProps) {
  const builderTab = useRef<HTMLButtonElement>(null);
  const tokensTab = useRef<HTMLButtonElement>(null);
  function move(key: string) {
    if (key === "ArrowLeft" || key === "ArrowRight") return !tokens;
    if (key === "Home") return false;
    if (key === "End") return true;
    return undefined;
  }
  return (
    <div className="overlay-tabs">
      <div role="tablist" aria-label="Streaming overlays">
        {[false, true].map((showTokens) => (
          <Button
            key={String(showTokens)}
            ref={showTokens ? tokensTab : builderTab}
            type="button"
            role="tab"
            id={`${id}-${showTokens}`}
            aria-controls={id}
            aria-selected={tokens === showTokens}
            tabIndex={tokens === showTokens ? 0 : -1}
            onClick={() => change(showTokens)}
            onKeyDown={(event) => {
              const next = move(event.key);
              if (next === undefined) return;
              event.preventDefault();
              change(next);
              (next ? tokensTab : builderTab).current?.focus();
            }}
          >
            {showTokens ? "Overlay tokens" : "Overlay builder"}
          </Button>
        ))}
      </div>
      {tokens && (
        <Button
          type="button"
          onClick={() => {
            reset();
            builderTab.current?.focus();
          }}
        >
          New overlay
        </Button>
      )}
    </div>
  );
}

type BuilderProps = {
  printer: Printer;
  printers: Printer[];
  select: (id: string) => void;
  options: OverlayOptions;
  change: (patch: Partial<OverlayOptions>) => void;
};

function Builder({ printer, printers, select, options: draft, change }: BuilderProps) {
  const [creating, setCreating] = useState<{ printer: Printer; options: OverlayOptions } | null>(null);
  const [issued, setIssued] = useState<IssuedLink | null>(null);
  function edit(patch: Partial<OverlayOptions>) {
    setIssued(null);
    change(patch);
  }
  const { camera } = printer;
  const hasCamera = !!camera && !camera.buddy && camera.kind !== "unsupported";
  const options = { ...draft, video: draft.video && hasCamera };
  return (
    <div className="overlay-builder">
      <Preview
        key={`${options.video}:${printer.overlay_revision?.join(":")}`}
        printer={printer}
        options={options}
        create={() => setCreating({ printer, options })}
      />
      <div className="overlay-settings">
        <Source {...{ printer, printers, select, hasCamera, options }} change={edit} />
        <SharedDetails options={options} change={edit} />
        <Appearance options={options} change={edit} />
      </div>
      {creating && (
        <CreateLink
          printer={creating.printer}
          options={creating.options}
          close={() => setCreating(null)}
          created={(link) => {
            setIssued(link);
            setCreating(null);
          }}
        />
      )}
      {issued && <BrowserSource key={issued.id} link={issued} close={() => setIssued(null)} />}
    </div>
  );
}
