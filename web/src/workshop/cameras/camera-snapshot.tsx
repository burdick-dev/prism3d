import { useEffect, useState } from "react";

type Picture = { url: string; receivedAt: number };

async function fetchPicture(path: string, signal: AbortSignal) {
  const response = await fetch(path, { signal, credentials: "same-origin" });
  if (!response.ok) throw new Error("No camera snapshot");
  return response.blob();
}

function useSnapshot(printerId: string, interval: number) {
  const [picture, setPicture] = useState<Picture | null>(null);
  const [unavailable, setUnavailable] = useState(false);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const controller = new AbortController();
    const path = `/api/printers/${encodeURIComponent(printerId)}/camera/snapshot`;
    let current: string | undefined;
    let next: ReturnType<typeof setTimeout> | undefined;

    function show(image: Blob) {
      if (current) URL.revokeObjectURL(current);
      current = URL.createObjectURL(image);
      const receivedAt = Date.now();
      setPicture({ url: current, receivedAt });
      setNow(receivedAt);
      setUnavailable(false);
    }

    async function refresh() {
      try {
        const image = await fetchPicture(path, controller.signal);
        if (!controller.signal.aborted) show(image);
      } catch {
        if (!controller.signal.aborted) setUnavailable(true);
      } finally {
        if (!controller.signal.aborted) next = setTimeout(() => void refresh(), interval * 1000);
      }
    }

    void refresh();
    const clock = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      controller.abort();
      clearTimeout(next);
      clearInterval(clock);
      if (current) URL.revokeObjectURL(current);
    };
  }, [printerId, interval]);
  return { picture, age: picture ? Math.max(0, Math.floor((now - picture.receivedAt) / 1000)) : 0, unavailable };
}

export function CameraSnapshot({ printerId, name, interval }: { printerId: string; name: string; interval: number }) {
  const { picture, age, unavailable } = useSnapshot(printerId, interval);
  return (
    <figure className="camera-snapshot" aria-label={`Camera snapshot, ${name}`}>
      {picture ? (
        <>
          <img src={picture.url} alt={`Snapshot from ${name}`} draggable={false} />
          <figcaption className="camera-snapshot-age">Snapshot · {age} s ago</figcaption>
        </>
      ) : (
        <p className="camera-placeholder">{unavailable ? "Snapshot unavailable" : "Getting a snapshot…"}</p>
      )}
    </figure>
  );
}
