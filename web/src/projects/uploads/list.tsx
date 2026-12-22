import { useRef } from "react";
import { Banner, Button } from "../../ui";
import { newAttempt, type PrintUploads, UploadRefused } from "../data/print-uploads";
import type { SendUpload } from "../data/use-print-uploads";
import { type ReturnPoint, uploadAddress, useReturnFocus } from "../location";
import { ProjectLink } from "../project-link";
import { Aside, UploadPage } from "./frame";
import { status } from "./status";

type Props = PrintUploads & { send: SendUpload; point?: ReturnPoint; focus: boolean };

export function UploadList({ uploads, scope, send, point, focus }: Props) {
  useReturnFocus(point, true);
  return (
    <UploadPage title="Your print uploads" focus={focus}>
      <section className="card project-panel" aria-label="Uploads">
        {uploads.length ? (
          <ul className="upload-list">
            {uploads.map((upload) => (
              <li key={upload.id}>
                <ProjectLink href={uploadAddress(upload.id)}>{upload.original.file_name}</ProjectLink>
                <p>{status(upload)}</p>
              </li>
            ))}
          </ul>
        ) : (
          <p>No print uploads yet.</p>
        )}
        <SendFile scope={scope} send={send} />
      </section>
      <Aside title="Only yours">Other people's uploads, projects and prints are never listed here.</Aside>
    </UploadPage>
  );
}

function SendFile({ scope, send }: { scope: string; send: SendUpload }) {
  const picker = useRef<HTMLInputElement>(null);
  const { error, isSuccess } = send;
  // Someone else may have signed in since this file was chosen.
  const attempt = send.variables?.scope === scope ? send.variables : undefined;
  const sending = send.isPending && attempt;
  return (
    <>
      {sending && <p role="status">Uploading {sending.file.name}…</p>}
      {isSuccess && attempt && <p role="status">Uploaded {attempt.file.name}.</p>}
      {error && attempt && <Unfinished name={attempt.file.name} error={error} retry={() => send.mutate(attempt)} />}
      <input
        ref={picker}
        hidden
        type="file"
        aria-label="Sliced file"
        accept=".gcode,.bgcode,.3mf"
        onChange={({ target }) => {
          const file = target.files?.[0];
          if (file) send.mutate(newAttempt(file, scope));
          // Allow choosing the same file again after fixing it.
          target.value = "";
        }}
      />
      <Button disabled={Boolean(sending)} onClick={() => picker.current?.click()}>
        Upload a file
      </Button>
    </>
  );
}

function Unfinished({ name, error, retry }: { name: string; error: Error; retry: () => void }) {
  const refused = error instanceof UploadRefused;
  return (
    <>
      <Banner>
        {refused ? `${name} wasn't uploaded.` : `Upload didn't finish. ${name} wasn't queued.`} {error.message}
      </Banner>
      {!refused && (
        <Button variant="secondary" onClick={retry}>
          Upload again
        </Button>
      )}
    </>
  );
}
