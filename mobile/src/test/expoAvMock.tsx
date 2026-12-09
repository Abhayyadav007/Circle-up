/**
 * Test double for expo-av. Use in a test file with:
 *   jest.mock("expo-av", () => require("@/test/expoAvMock"));
 * The fake <Video> renders a host view carrying its props, so tests can read
 * `source`, `shouldPlay`, `isLooping` and call `onPlaybackStatusUpdate` / `onError`.
 */
import { createElement } from "react";

export const ResizeMode = { CONTAIN: "contain", COVER: "cover", STRETCH: "stretch" };

export function Video(props: Record<string, unknown>) {
  return createElement("View", { testID: "expo-av-video", ...props });
}
