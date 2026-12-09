import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";

import type { VideoDto } from "@/api/types";

import { uploadVideo, type UploadFile, type UploadMeta, type UploadProgress } from "../api/uploadApi";

export type UploadState =
  | { status: "idle" }
  | ({ status: "uploading" } & UploadProgress)
  | { status: "done"; video: VideoDto }
  | { status: "error"; message: string };

function messageOf(err: unknown): string {
  if (err && typeof err === "object" && "message" in err) return String((err as { message: unknown }).message);
  return "Something went wrong. Try again.";
}

/** Drives one upload at a time; `retry` replays the last input after a failure. */
export function useUpload() {
  const qc = useQueryClient();
  const [state, setState] = useState<UploadState>({ status: "idle" });
  const last = useRef<{ file: UploadFile; meta: UploadMeta } | null>(null);

  const start = useCallback(
    async (file: UploadFile, meta: UploadMeta) => {
      last.current = { file, meta };
      setState({ status: "uploading", phase: "uploading", fraction: 0 });
      try {
        const video = await uploadVideo(file, meta, (p) => setState({ status: "uploading", ...p }));
        setState({ status: "done", video });
        qc.invalidateQueries({ queryKey: ["feed"] });
        qc.invalidateQueries({ queryKey: ["videos"] });
        qc.invalidateQueries({ queryKey: ["studio"] });
      } catch (err) {
        setState({ status: "error", message: messageOf(err) });
      }
    },
    [qc],
  );

  const retry = useCallback(async () => {
    if (last.current) await start(last.current.file, last.current.meta);
  }, [start]);

  const reset = useCallback(() => setState({ status: "idle" }), []);

  return { state, start, retry, reset };
}
