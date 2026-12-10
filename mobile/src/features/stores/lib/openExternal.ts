import { Linking } from "react-native";

import { isOpenableUrl } from "./rules";

/** Opens a shop URL in the browser. Returns false (and never calls Linking) for non-web URLs or failures. */
export async function openExternal(url: string): Promise<boolean> {
  if (!isOpenableUrl(url)) return false;
  try {
    await Linking.openURL(url);
    return true;
  } catch {
    return false;
  }
}
