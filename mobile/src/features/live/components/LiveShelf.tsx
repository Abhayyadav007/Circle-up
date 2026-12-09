import { FlatList, Pressable, StyleSheet, View } from "react-native";

import { RemoteImage, Text } from "@/components/ui";
import { formatCount } from "@/features/videos/format";
import { colors, radius, spacing } from "@/theme";

import type { LiveStreamDto } from "../api/types";

/** Horizontal "Live now" shelf for the Videos tab. Renders nothing when nobody is live. */
export function LiveShelf({ streams, onOpen }: { streams: LiveStreamDto[]; onOpen: (streamId: string) => void }) {
  if (streams.length === 0) return null;

  return (
    <View style={styles.shelf}>
      <Text variant="heading" style={styles.heading}>
        Live now
      </Text>
      <FlatList
        horizontal
        showsHorizontalScrollIndicator={false}
        data={streams}
        keyExtractor={(s) => s.id}
        contentContainerStyle={styles.row}
        renderItem={({ item }) => (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Open live stream ${item.title}`}
            onPress={() => onOpen(item.id)}
            style={styles.tile}
          >
            <View>
              <RemoteImage compact uri={item.thumbnail_url} style={styles.thumb} />
              <View style={styles.badge}>
                <Text variant="caption" color="textInverse" style={styles.badgeText}>
                  LIVE
                </Text>
              </View>
            </View>
            <Text variant="bodyStrong" numberOfLines={2}>
              {item.title}
            </Text>
            <Text variant="caption" color="textSecondary" numberOfLines={1}>
              {item.author.display_name ?? item.author.username} · {formatCount(item.viewer_count)} watching
            </Text>
          </Pressable>
        )}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  shelf: { gap: spacing.sm },
  heading: { paddingHorizontal: spacing.lg },
  row: { paddingHorizontal: spacing.lg, gap: spacing.md },
  tile: { width: 200, gap: spacing.xs },
  thumb: { width: 200, aspectRatio: 16 / 9, borderRadius: radius.md },
  badge: {
    position: "absolute",
    left: spacing.sm,
    top: spacing.sm,
    backgroundColor: colors.danger,
    borderRadius: radius.sm,
    paddingHorizontal: spacing.xs,
  },
  badgeText: { fontWeight: "700" },
});
