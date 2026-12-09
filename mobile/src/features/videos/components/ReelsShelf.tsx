import { FlatList, Image, Pressable, StyleSheet, View } from "react-native";

import type { VideoDto } from "@/api/types";
import { Text } from "@/components/ui";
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
        keyExtractor={(r) => r.id}
        contentContainerStyle={styles.row}
        renderItem={({ item, index }) => (
          <Pressable
            accessibilityLabel={`Open reel ${index + 1}`}
            accessibilityRole="button"
            onPress={() => onOpenReel(item.id)}
            style={styles.tile}
          >
            {item.thumbnail_url ? (
              <Image source={{ uri: item.thumbnail_url }} style={styles.thumb} resizeMode="cover" />
            ) : (
              <View style={styles.thumb} />
            )}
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
  views: { position: "absolute", left: spacing.sm, bottom: spacing.sm },
});
