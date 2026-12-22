import { type ReactNode, useState } from "react";
import { Banner, Button } from "../../ui";
import type { Change, KeptReason, PrintUpload } from "../data/print-uploads";
import { useUploadChange } from "../data/use-print-uploads";
import { Aside, UploadPage } from "./frame";
import { keptReason, onDay, recoverableUntil, soon, status } from "./status";

type Act = { change: (change: Change) => void; busy: boolean };

export function UploadDetail({ upload, focus }: { upload: PrintUpload; focus: boolean }) {
  const [asking, setAsking] = useState(false);
  // Take focus again when the confirmation closes, but not on a first load.
  const [asked, setAsked] = useState(false);
  const save = useUploadChange(upload.id);
  const act = { change: save.mutate, busy: save.isPending };
  function ask(open: boolean) {
    setAsking(open);
    setAsked(true);
  }
  function discard() {
    save.mutate({ discarded: true }, { onSettled: () => ask(false) });
  }
  // A print may start using the file while the question is open.
  if (asking && upload.state === "unused") {
    return <Confirm upload={upload} busy={act.busy} discard={discard} keep={() => ask(false)} />;
  }
  const recovered = save.isSuccess && "discarded" in save.variables && !save.variables.discarded;
  return (
    <UploadPage title="Print upload" focus={focus || asked}>
      <section className="card project-panel" aria-label={upload.original.file_name}>
        <h2>{upload.original.file_name}</h2>
        <p title={upload.original.sha256}>{shortHash(upload.original.sha256)}</p>
        {save.isError && <Banner>{save.error.message}</Banner>}
        <Body upload={upload} {...act} recovered={recovered} ask={() => ask(true)} />
      </section>
      <Note upload={upload} />
    </UploadPage>
  );
}

const shortHash = (hash: string) => `${hash.slice(0, 8)}…${hash.slice(-8)}`;

function Confirm(props: { upload: PrintUpload; busy: boolean; discard: () => void; keep: () => void }) {
  const { upload, busy, discard, keep } = props;
  return (
    <UploadPage title="Discard this upload?" focus>
      <section className="card project-panel" aria-label={upload.original.file_name}>
        <h2>{upload.original.file_name}</h2>
        <p>
          You can recover it until {recoverableUntil()}. After that it is removed for good and can't be brought back.
        </p>
        <div className="project-chips">
          <Button disabled={busy} onClick={discard}>
            Discard
          </Button>
          <Button variant="secondary" disabled={busy} onClick={keep}>
            Keep upload
          </Button>
        </div>
      </section>
      <Aside title="No print needs it">
        This upload isn't waiting on any printer, so discarding it doesn't affect a print.
      </Aside>
    </UploadPage>
  );
}

function Body({ upload, recovered, ask, ...act }: Act & { upload: PrintUpload; recovered: boolean; ask: () => void }) {
  if (upload.state === "kept") return <Kept upload={upload} {...act} />;
  if (upload.state === "discarded") return <Discarded upload={upload} {...act} />;
  return (
    <>
      <Unused upload={upload} recovered={recovered} />
      <div className="project-chips">
        <Button disabled={act.busy} onClick={() => act.change({ pinned: true })}>
          {soon(upload) === null ? "Pin" : "Pin to keep"}
        </Button>
        <Button variant="secondary" disabled={act.busy} onClick={ask}>
          Discard
        </Button>
      </div>
    </>
  );
}

function Unused({ upload, recovered }: { upload: PrintUpload; recovered: boolean }) {
  const date = onDay(upload.removes_at ?? upload.uploaded_at);
  if (recovered) {
    return (
      <>
        <p role="status" className="upload-recovered">
          Recovered
        </p>
        <p>Its 30 days start again today. Removed automatically on {date} unless you pin it.</p>
      </>
    );
  }
  const days = soon(upload);
  return (
    <>
      <p>Uploaded {onDay(upload.uploaded_at)} · Not used yet</p>
      {days === null ? (
        <p>Removed automatically on {date} unless you pin it.</p>
      ) : (
        <p className="upload-soon">
          Removed automatically {within(days)}, on {date}
        </p>
      )}
    </>
  );
}

const within = (days: number) => (days <= 1 ? "within a day" : `in ${days} days`);

function Discarded({ upload, change, busy }: Act & { upload: PrintUpload }) {
  return (
    <>
      <p>{status(upload)}</p>
      <p>It can't be printed while it is discarded.</p>
      <Button disabled={busy} onClick={() => change({ discarded: false })}>
        Recover
      </Button>
    </>
  );
}

const blocked: Record<KeptReason, ReactNode> = {
  print: (
    <>
      <p className="upload-blocked">Can't discard while a print needs it</p>
      <p>
        You can discard this upload after the print finishes or is cancelled. Until then it is kept and won't expire.
      </p>
    </>
  ),
  unconfirmed_print: (
    <>
      <p className="upload-blocked">Can't discard yet</p>
      <p>
        Prism3D can't yet tell whether this print started. The upload is kept until that is settled, however long it
        takes.
      </p>
    </>
  ),
  recorded_print: <p>An upload used by a recorded print can't be discarded here.</p>,
  library: <p>It now follows that project's rules, so Discard isn't offered here.</p>,
  pinned: <p>Unpin it first if you want to discard it.</p>,
};

function Kept({ upload, change, busy }: Act & { upload: PrintUpload }) {
  const reason = keptReason(upload);
  return (
    <>
      <p>{status(upload)}</p>
      {reason && blocked[reason]}
      {upload.reasons.includes("pinned") && (
        <Button variant="secondary" disabled={busy} onClick={() => change({ pinned: false })}>
          Unpin
        </Button>
      )}
    </>
  );
}

function Note({ upload }: { upload: PrintUpload }) {
  if (upload.state === "kept") {
    return <Aside title="Kept for you">Nothing removes this upload automatically while this is true.</Aside>;
  }
  if (upload.state === "discarded") {
    return (
      <Aside title={`After ${onDay(upload.removes_at ?? Date.now())}`}>
        The file is removed for good. To print it again, upload it again.
      </Aside>
    );
  }
  if (soon(upload) !== null) return <Aside title="Keep it longer">Pin it to stop automatic removal.</Aside>;
  return (
    <Aside title="Only you can see this">
      This upload is private to your profile. Other people can't open it or see its name.
    </Aside>
  );
}
