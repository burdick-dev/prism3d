/** A fixture-side SSE transport; browser clients still use native EventSource. */
export function eventStream() {
  const peers = new Set<ReadableStreamDefaultController<Uint8Array>>();
  const encoder = new TextEncoder();
  return {
    response() {
      let peer: ReadableStreamDefaultController<Uint8Array> | undefined;
      const stream = new ReadableStream<Uint8Array>({
        start(controller) {
          peer = controller;
          peers.add(controller);
          controller.enqueue(encoder.encode(": open\n\n"));
        },
        cancel() {
          if (peer) peers.delete(peer);
        },
      });
      return new Response(stream, { headers: { "Content-Type": "text/event-stream", "Cache-Control": "no-store" } });
    },
    publish(type: string, data: object) {
      const frame = encoder.encode(`event: ${type}\ndata: ${JSON.stringify(data)}\n\n`);
      for (const peer of peers) peer.enqueue(frame);
    },
  };
}
