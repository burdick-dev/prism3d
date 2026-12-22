import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type Attempt, type Change, changeUpload, getUploads, sendUpload } from "./print-uploads";
import { useRecheck } from "./use-recheck";

const key = ["print-uploads"] as const;

export function usePrintUploads() {
  const { hidden, check } = useRecheck();
  const query = useQuery({
    queryKey: [...key, check],
    queryFn: ({ signal }) => getUploads(signal),
    networkMode: "always",
    // Keep an upload in progress mounted while checking who is signed in.
    placeholderData: keepPreviousData,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    gcTime: 0,
  });
  return { query, concealed: hidden || query.isPlaceholderData };
}

// Wait for the new list before reporting a result, even after a failure: the
// change may have been saved, or a print may have started using the file.
function useRefresh() {
  const client = useQueryClient();
  return async () => {
    // A read that started before the change would otherwise be reused.
    await client.cancelQueries({ queryKey: key });
    await client.invalidateQueries({ queryKey: key });
  };
}

export function useUploadChange(id: string) {
  return useMutation({
    networkMode: "always",
    mutationFn: (change: Change) => changeUpload(id, change),
    onSettled: useRefresh(),
  });
}

export type SendUpload = ReturnType<typeof useSendUpload>;

export function useSendUpload() {
  return useMutation({
    networkMode: "always",
    mutationFn: (attempt: Attempt) => sendUpload(attempt),
    onSettled: useRefresh(),
  });
}
