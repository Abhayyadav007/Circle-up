import { ResizeMode, Video, type AVPlaybackStatus } from "expo-av";
import { useState } from "react";
import { Pressable, StyleSheet, View, type StyleProp, type ViewStyle } from "react-native";

import { Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

export type PlayerProgress = { positionMs: number; durationMs: number | null };

export type VideoPlayerProps = {
  /** HLS master playlist. iOS (AVPlayer) and Android (ExoPlayer) adapt quality natively. */
  hlsUrl: string | null;
  autoplay?: boolean;
  loop?: boolean;
  onProgress?: (progress: PlayerProgress) => void;
  /** "contain" for the watch page, "cover" for full-screen reels. */
  resizeMode?: "contain" | "cover";
  style?: StyleProp<ViewStyle>;
};

/** The single player component (watch page, reels pager). Wraps expo-av. */
export function VideoPlayer({
  hlsUrl,
  autoplay = false,
  loop = false,
  onProgress,
  resizeMode = "contain",
  style,
}: VideoPlayerProps) {
  const [failed, setFailed] = useState(false);

  if (!hlsUrl) {
    return (
      <View style={[styles.box, style]}>
        <Text color="textInverse">Video unavailable</Text>
      </View>
    );
  }

  if (failed) {
    return (
      <View style={[styles.box, style]}>
        <Text color="textInverse">This video can't be played right now.</Text>
        <Pressable onPress={() => setFailed(false)} accessibilityRole="button">
          <Text variant="bodyStrong" color="textInverse" style={styles.retry}>
            Try again
          </Text>
        </Pressable>
      </View>
    );
  }

  const handleStatus = (status: AVPlaybackStatus) => {
    if (!status.isLoaded) return;
    onProgress?.({ positionMs: status.positionMillis, durationMs: status.durationMillis ?? null });
  };

  return (
    <Video
      style={[styles.video, style]}
      source={{ uri: hlsUrl }}
      shouldPlay={autoplay}
      isLooping={loop}
      useNativeControls
      resizeMode={resizeMode === "cover" ? ResizeMode.COVER : ResizeMode.CONTAIN}
      onPlaybackStatusUpdate={handleStatus}
      onError={() => setFailed(true)}
    />
  );
}

const styles = StyleSheet.create({
  video: { width: "100%", aspectRatio: 16 / 9, backgroundColor: colors.textPrimary },
  box: {
    width: "100%",
    aspectRatio: 16 / 9,
    backgroundColor: colors.textPrimary,
    alignItems: "center",
    justifyContent: "center",
    gap: spacing.sm,
  },
  retry: { textDecorationLine: "underline" },
});
