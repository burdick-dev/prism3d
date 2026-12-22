import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type Attempt, type Change, changeUpload, getUploads, sendUpload } from "./print-uploads";

const key = ["print-uploads"] as const;

export function usePrintUploads() {
  return useQuery({
    queryKey: key,
    queryFn: ({ signal }) => getUploads(signal),
    networkMode: "always",
    // Another tab can sign in as someone else, and a deadline can pass.
    refetchOnMount: "always",
    refetchOnWindowFocus: "always",
    gcTime: 0,
  });
}

// Wait for the new list before reporting a result, even after a failure: the
// change may have been saved, or a print may have started using the file.
function useRefresh() {
  const client = useQueryClient();
  return () => client.invalidateQueries({ queryKey: key });
}

export function useUploadChange(id: string) {
  return useMutation({
    networkMode: "always",
    mutationFn: (change: Change) => changeUpload(id, change),
    onSettled: useRefresh(),
  });
}

export function useSendUpload() {
  return useMutation({
    networkMode: "always",
    mutationFn: (attempt: Attempt) => sendUpload(attempt),
    onSettled: useRefresh(),
  });
}
