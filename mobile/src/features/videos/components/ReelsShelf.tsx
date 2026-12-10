import { FlatList, Pressable, StyleSheet, View } from "react-native";

import type { VideoDto } from "@/api/types";
import { RemoteImage, Text } from "@/components/ui";
import { itemKey } from "@/features/ads/lib/itemKey";
import { colors, radius, spacing } from "@/theme";

import { formatCount } from "../format";

export function ReelsShelf({
  reels,
  onOpenReel,
}: {
  reels: VideoDto[];
  onOpenReel: (reelId: string) => void;
}) {
  if (reels.length === 0) return null;

  return (
    <View style={styles.shelf}>
      <Text variant="heading" style={styles.heading}>
        Reels
      </Text>
      <FlatList
        horizontal
        showsHorizontalScrollIndicator={false}
        data={reels}
        keyExtractor={itemKey}
        contentContainerStyle={styles.row}
        renderItem={({ item, index }) => (
          <Pressable
            accessibilityLabel={`Open reel ${index + 1}`}
            accessibilityRole="button"
            onPress={() => onOpenReel(item.id)}
            style={styles.tile}
          >
            <RemoteImage compact uri={item.thumbnail_url} style={styles.thumb} />
            {item.sponsored ? (
              <Text variant="caption" color="textInverse" style={styles.sponsored}>
                {item.sponsored.label || "Sponsored"}
              </Text>
            ) : null}
            <Text variant="caption" color="textInverse" style={styles.views}>
              ▶ {formatCount(item.view_count)}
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
  row: { paddingHorizontal: spacing.lg, gap: spacing.sm },
  tile: { width: 110, borderRadius: radius.md, overflow: "hidden" },
  thumb: { width: 110, aspectRatio: 9 / 16, backgroundColor: colors.surfaceAlt },
  sponsored: { position: "absolute", left: spacing.sm, top: spacing.sm },
  views: { position: "absolute", left: spacing.sm, bottom: spacing.sm },
});
