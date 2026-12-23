import { useRef, useState } from "react";
import { appHref } from "../app-path";
import { Banner, Button, PageHeader } from "../ui";
import { Progress } from "./actions";
import { CaptureSettings } from "./capture-settings";
import { type Clip, rendering, useTimelapses } from "./data";
import { Editor } from "./editor";
import { Gallery } from "./gallery";
import { Viewer } from "./viewer";
import "./timelapses.css";

type Panel = Pick<Clip, "id" | "revision"> & { view: "watch" | "edit" | "copy" | "replace" };
type Destination = Panel | "changed" | null;

function ClipPanel({
  clip,
  view,
  navigate,
}: {
  clip: Clip;
  view: Panel["view"];
  navigate: (panel: Destination) => void;
}) {
  const open = (view: Panel["view"]) => navigate({ id: clip.id, revision: clip.revision, view });
  if (view === "watch") return <Viewer clip={clip} edit={() => open("edit")} />;
  if (view === "edit") return <Editor clip={clip} submitted={open} onConflict={() => navigate("changed")} />;
  return (
    <>
      <PageHeader title={view === "copy" ? "Rendering a copy" : "Replacing original"} />
      <section className="card tl-render">
        <h2>{clip.name}</h2>
        {clip.render && <Progress clip={clip} render={clip.render} close={() => navigate(null)} />}
      </section>
    </>
  );
}

function GalleryHeader() {
  return (
    <>
      <p className="tl-back">
        <a href={appHref("/")}>Printers</a> / Timelapses
      </p>
      <PageHeader
        title="Timelapses"
        action={
          <a className="tl-link" href={appHref("/timelapses?view=settings")}>
            Capture settings
          </a>
        }
      />
    </>
  );
}

function SettingsHeader() {
  return (
    <>
      <a className="tl-back" aria-label="Timelapses" href={appHref("/timelapses")}>
        ← Timelapses
      </a>
      <PageHeader title="Capture settings" />
    </>
  );
}

type Library = NonNullable<ReturnType<typeof useTimelapses>["data"]>;

function selected(clips: Clip[], panel: Panel) {
  const clip = clips.find(({ id }) => id === panel.id);
  if (clip?.state !== "ready" || clip.revision !== panel.revision) return;
  if (panel.view === "watch" || panel.view === "edit" || rendering(clip)) return clip;
  return undefined;
}

function Browser({ data, focus }: { data: Library; focus: () => void }) {
  const [filter, setFilter] = useState("");
  const [panel, setPanel] = useState<Destination>(null);
  function navigate(next: Destination) {
    setPanel(next);
    focus();
  }
  if (panel && panel !== "changed") {
    const clip = selected(data.clips, panel);
    if (clip)
      return (
        <>
          <Button className="tl-back" aria-label="Timelapses" onClick={() => navigate(null)}>
            ← Timelapses
          </Button>
          <ClipPanel clip={clip} view={panel.view} navigate={navigate} />
        </>
      );
    // A completed render or removed clip must not reopen if another job appears later.
    setPanel(panel.view === "edit" || panel.view === "watch" ? "changed" : null);
  }
  return (
    <>
      <GalleryHeader />
      {panel === "changed" && <Banner>This timelapse changed. Review the latest recording before editing.</Banner>}
      <Gallery
        {...data}
        filter={filter}
        setFilter={setFilter}
        open={({ id, revision }, view) => navigate({ id, revision, view })}
      />
    </>
  );
}

export function Timelapses() {
  const settings = new URLSearchParams(window.location.search).get("view") === "settings";
  const { data, isError, isPending, refetch } = useTimelapses();
  const top = useRef<HTMLDivElement>(null);
  return (
    <div className="timelapses" ref={top} tabIndex={-1}>
      {settings && <SettingsHeader />}
      {isPending && <p role="status">Loading timelapses…</p>}
      {isError && (
        <Banner code="load_failed">
          Could not load timelapses.{" "}
          <Button variant="secondary" onClick={() => void refetch()}>
            Reload
          </Button>
        </Banner>
      )}
      {data &&
        (settings ? (
          <CaptureSettings printers={data.printers} stale={isError} />
        ) : (
          <Browser data={data} focus={() => top.current?.focus()} />
        ))}
    </div>
  );
}
