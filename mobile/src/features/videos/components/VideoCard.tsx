import { Image, Pressable, StyleSheet, View } from "react-native";

import type { VideoDto } from "@/api/types";
import { Avatar, Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

import { formatCount, formatDuration } from "../format";

export function VideoCard({
  video,
  onPress,
  onPressAuthor,
}: {
  video: VideoDto;
  onPress: (video: VideoDto) => void;
  onPressAuthor?: (username: string) => void;
}) {
  const authorName = video.author.display_name ?? video.author.username;

  return (
    <Pressable onPress={() => onPress(video)} accessibilityRole="button" style={styles.card}>
      <View style={styles.thumbBox}>
        {video.thumbnail_url ? (
          <Image
            accessibilityLabel="Thumbnail"
            source={{ uri: video.thumbnail_url }}
            style={styles.thumb}
            resizeMode="cover"
          />
        ) : (
          <View testID="thumbnail-placeholder" style={styles.thumb} />
        )}
        <View style={styles.duration}>
          <Text variant="caption" color="textInverse">
            {formatDuration(video.duration_ms)}
          </Text>
        </View>
      </View>
      <View style={styles.meta}>
        <Pressable
          accessibilityLabel={`Open ${video.author.username}'s profile`}
          onPress={() => onPressAuthor?.(video.author.username)}
        >
          <Avatar uri={video.author.avatar_url} name={video.author.username} size={36} />
        </Pressable>
        <View style={styles.text}>
          <Text variant="bodyStrong" numberOfLines={2}>
            {video.title}
          </Text>
          <Text variant="caption" color="textSecondary">
            {authorName} · {formatCount(video.view_count)} views
          </Text>
        </View>
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  card: { gap: spacing.sm },
  thumbBox: { borderRadius: radius.md, overflow: "hidden" },
  thumb: { width: "100%", aspectRatio: 16 / 9, backgroundColor: colors.surfaceAlt },
  duration: {
    position: "absolute",
    right: spacing.sm,
    bottom: spacing.sm,
    backgroundColor: "rgba(0,0,0,0.75)",
    borderRadius: radius.sm,
    paddingHorizontal: spacing.xs,
  },
  meta: { flexDirection: "row", gap: spacing.sm },
  text: { flex: 1 },
});
