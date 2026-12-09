import { Linking } from "react-native";

/** Open a deep link; false when no app can handle it (caller shows a fallback). */
export async function openLink(url: string): Promise<boolean> {
  try {
    if (!(await Linking.canOpenURL(url))) return false;
    await Linking.openURL(url);
    return true;
  } catch {
    return false;
  }
}
