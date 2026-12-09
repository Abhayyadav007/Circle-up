import { useEffect, useState } from "react";
import { Image, type ImageResizeMode, Pressable, StyleSheet, View, type ViewStyle } from "react-native";
import type { StyleProp } from "react-native";

import { colors, spacing } from "@/theme";

import { Text } from "./Text";

export type RemoteImageProps = {
  uri?: string | null;
  style?: StyleProp<ViewStyle>;
  resizeMode?: ImageResizeMode;
  accessibilityLabel?: string;
  /** Tiny slots (avatars, grid cells): show only the retry glyph, no message. */
  compact?: boolean;
};

type Status = "loading" | "loaded" | "failed";

/**
 * Network image with a neutral placeholder while loading and a tappable retry
 * state on failure (never a blank box). `uri` of null/undefined renders just the
 * placeholder.
 */
export function RemoteImage({ uri, style, resizeMode = "cover", accessibilityLabel, compact }: RemoteImageProps) {
  const [status, setStatus] = useState<Status>("loading");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    setStatus("loading");
    setAttempt(0);
  }, [uri]);

  const showPlaceholder = !uri || status === "loading";

  return (
    <View testID="remote-image-box" style={[styles.box, style]}>
      {uri && status !== "failed" ? (
        <Image
          key={attempt}
          testID="remote-image"
          accessibilityLabel={accessibilityLabel}
          source={{ uri }}
          style={StyleSheet.absoluteFill}
          resizeMode={resizeMode}
          onLoad={() => setStatus("loaded")}
          onError={() => setStatus("failed")}
        />
      ) : null}
      {showPlaceholder ? <View testID="remote-image-placeholder" style={styles.placeholder} /> : null}
      {uri && status === "failed" ? (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Retry loading image"
          onPress={() => {
            setStatus("loading");
            setAttempt((n) => n + 1);
          }}
          style={styles.failed}
        >
          <Text variant="bodyStrong" color="textSecondary">
            ↻
          </Text>
          {compact ? null : (
            <Text variant="caption" color="textSecondary">
              Couldn&apos;t load image
            </Text>
          )}
          {compact ? null : (
            <Text variant="caption" color="primary">
              Retry
            </Text>
          )}
        </Pressable>
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  box: { backgroundColor: colors.surfaceAlt, overflow: "hidden" },
  placeholder: { ...StyleSheet.absoluteFillObject, backgroundColor: colors.surfaceAlt },
  failed: {
    ...StyleSheet.absoluteFillObject,
    alignItems: "center",
    justifyContent: "center",
    gap: spacing.xs,
    backgroundColor: colors.surfaceAlt,
  },
});
