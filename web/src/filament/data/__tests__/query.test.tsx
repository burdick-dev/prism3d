import { describe, expect, test } from "bun:test";
import { act, renderHook, waitFor } from "@testing-library/react";
import { refresh, unread, useRead } from "../query";
import { SignedOut } from "../request";

/** Answers in the order they are asked for, each when the test gives it. */
function answers() {
  const waiting: { give: (value: string) => void; fail: (error: Error) => void }[] = [];
  const read = () =>
    new Promise<string>((resolve, reject) => {
      waiting.push({ give: resolve, fail: reject });
    });
  const give = (index: number, value: string) => act(async () => waiting[index]?.give(value));
  const fail = (index: number, error: Error) => act(async () => waiting[index]?.fail(error));
  return { read, give, fail, asked: () => waiting.length };
}

describe("reading an answer", () => {
  test("a change made while the first read is on its way is read again after it", async () => {
    const { read, give, asked } = answers();
    const { result } = renderHook(() => useRead(["places"], read));
    await waitFor(() => expect(asked()).toBe(1));

    // The place was added after the first read had begun, so that read may not have it.
    await act(async () => {
      void refresh(["places"]);
    });
    await give(0, "before the new place");
    await waitFor(() => expect(asked()).toBe(2));
    await give(1, "with the new place");

    await waitFor(() => expect(result.current.value).toBe("with the new place"));
  });

  test("keeps the last answer under the error when reading it again fails", async () => {
    const { read, give, fail } = answers();
    const first = renderHook(() => useRead(["shelf"], read));
    await give(0, "your spools");
    await waitFor(() => expect(first.result.current.value).toBe("your spools"));
    first.unmount();

    const again = renderHook(() => useRead(["shelf"], read));
    expect(again.result.current.value).toBe("your spools");
    await fail(1, new Error("500"));

    await waitFor(() => expect(again.result.current.error).toBe(unread));
    expect(again.result.current.value).toBe("your spools");
  });

  test("sets no error when you are signed out: the sign-in page is on its way", async () => {
    const { read, fail } = answers();
    const { result } = renderHook(() => useRead(["spool"], read));
    await fail(0, new SignedOut());

    expect(result.current).toEqual({ value: null, error: null });
  });

  test("a form's answer never starts from the last visit's: it waits for this visit's", async () => {
    const { read, give } = answers();
    const first = renderHook(() => useRead(["like K7Q2M"], read, { fresh: true }));
    await give(0, "bought from Store A");
    await waitFor(() => expect(first.result.current.value).toBe("bought from Store A"));
    first.unmount();

    const again = renderHook(() => useRead(["like K7Q2M"], read, { fresh: true }));
    expect(again.result.current.value).toBeNull();
    await give(1, "bought from Store B");

    await waitFor(() => expect(again.result.current.value).toBe("bought from Store B"));
  });

  test("a form never takes the answer to a read an earlier visit began", async () => {
    const { read, give, asked } = answers();
    const first = renderHook(() => useRead(["like K7Q2M"], read, { fresh: true }));
    await waitFor(() => expect(asked()).toBe(1));
    // Left before the store's name came back; the store is changed meanwhile.
    first.unmount();

    const again = renderHook(() => useRead(["like K7Q2M"], read, { fresh: true }));
    await waitFor(() => expect(asked()).toBe(2));
    await give(0, "bought from Store A");
    expect(again.result.current.value).toBeNull();
    await give(1, "bought from Store B");

    await waitFor(() => expect(again.result.current.value).toBe("bought from Store B"));
  });
});
