import type { UploadFile } from "../api/uploadApi";

/** The API accepts only mp4 and quicktime sources. */
export function contentTypeFor(uri: string, mime: string | null | undefined): UploadFile["contentType"] {
  if (mime === "video/quicktime" || /\.mov$/i.test(uri)) return "video/quicktime";
  return "video/mp4";
}
