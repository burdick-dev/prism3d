import { useEffect } from "react";
import { Banner, Button } from "../../ui";
import { needsSignIn } from "../data/library-api";
import type { PrintUploads as PrintUploadList } from "../data/print-uploads";
import { type SendUpload, usePrintUploads, useSendUpload } from "../data/use-print-uploads";
import { type ReturnPoint, UPLOADS, uploadId, WORKSPACE } from "../location";
import { ProjectLink } from "../project-link";
import { UploadDetail } from "./detail";
import { UploadPage } from "./frame";
import { UploadList } from "./list";

type Props = { path: string; focus: boolean; point?: ReturnPoint | undefined; onScope: (scope: string) => void };

export function PrintUploads({ path, focus, point, onScope }: Props) {
  const { query, concealed } = usePrintUploads();
  // Losing the connection fails the list too. Keep the attempt so it can be sent again.
  const send = useSendUpload();
  const scope = query.data?.scope;
  useEffect(() => {
    if (scope) onScope(scope);
  }, [scope, onScope]);
  // Someone else signed in. Forget the file, also if the first person returns.
  const { variables: attempt, reset } = send;
  useEffect(() => {
    if (scope && attempt && attempt.scope !== scope) reset();
  }, [scope, attempt, reset]);
  if (query.isPending) return <p role="status">Loading print uploads…</p>;
  if (query.isError) return <ReadFailure signIn={needsSignIn(query.error)} retry={() => void query.refetch()} />;
  return (
    <div hidden={concealed}>
      <Screen path={path} focus={focus} point={point} data={query.data} send={send} fetching={query.isFetching} />
    </div>
  );
}

type ScreenProps = Omit<Props, "onScope"> & { data: PrintUploadList; send: SendUpload; fetching: boolean };

function Screen({ path, focus, point, data, send, fetching }: ScreenProps) {
  if (path === UPLOADS) return <UploadList {...data} send={send} point={point} focus={focus && !point} />;
  const upload = data.uploads.find(({ id }) => id === uploadId(path));
  // Wait for a fresh list before saying that a file is gone.
  if (!upload && fetching) return <p role="status">Loading print uploads…</p>;
  return upload ? <UploadDetail key={upload.id} upload={upload} focus={focus} /> : <Missing focus={focus} />;
}

function ReadFailure({ signIn, retry }: { signIn: boolean; retry: () => void }) {
  return (
    <UploadPage title="Your print uploads">
      <section className="card project-panel">
        <Banner>{signIn ? "Sign in to see your print uploads." : "Couldn't load your print uploads."}</Banner>
        <Button onClick={retry}>Try again</Button>
      </section>
    </UploadPage>
  );
}

function Missing({ focus }: { focus: boolean }) {
  return (
    <UploadPage title="Print upload" focus={focus}>
      <section className="card project-panel">
        <h2>This upload isn't available</h2>
        <p>It may belong to someone else or may have been removed. Nothing more is shown.</p>
        <ProjectLink className="project-open" href={WORKSPACE}>
          Back to Workspace
        </ProjectLink>
      </section>
    </UploadPage>
  );
}
