import { uploadToStorage } from "@/features/post/api/postApi";

import { storesApi } from "./storesApi";

/** Presign -> PUT to storage; resolves with the object key to send in `image_keys` / `logo_key`. */
export async function uploadStoreImage(uri: string, contentType: string): Promise<string> {
  const presigned = await storesApi.createImageUpload(contentType);
  await uploadToStorage(presigned, uri, contentType);
  return presigned.key;
}
