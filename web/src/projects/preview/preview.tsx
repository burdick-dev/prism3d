import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Banner } from "../../ui";
import { PreviewProblem } from "./limits";
import { MeshView } from "./mesh-view";
import { type PreviewRevision, readPreview } from "./read-preview";

function usePreview(project: string, revision: PreviewRevision) {
  return useQuery({
    queryKey: ["revision-preview", project, revision.id, revision.file_name, revision.size],
    queryFn: ({ signal }) => readPreview(project, revision, signal),
    networkMode: "always",
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

export function Preview({ project, revision }: { project: string; revision: PreviewRevision }) {
  const result = usePreview(project, revision);
  if (result.isPending) return <p role="status">Loading preview…</p>;
  if (result.isError) {
    const code = result.error instanceof PreviewProblem ? result.error.code : undefined;
    return <Banner code={code}>{result.error.message}</Banner>;
  }
  return <Content data={result.data} name={revision.file_name} />;
}

function Content({ data, name }: { data: string | Blob | Float32Array; name: string }) {
  if (data instanceof Blob) return <Picture image={data} name={name} />;
  if (data instanceof Float32Array) return <MeshView mesh={data} name={name} />;
  return (
    <section aria-label="Text preview">
      <textarea aria-label="Revision text" className="preview-text" rows={16} readOnly value={data} />
    </section>
  );
}

function Picture({ image, name }: { image: Blob; name: string }) {
  const [src, setSrc] = useState<string>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const url = URL.createObjectURL(image);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [image]);
  if (failed) return <Banner code="decode_failed">Could not decode this image.</Banner>;
  return src && <img src={src} alt={name} onError={() => setFailed(true)} />;
}
