import { Pressable, StyleSheet, View } from "react-native";

import { RemoteImage, Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

import type { ContentItem } from "../api/types";
import { formatCount, formatDuration } from "../lib/format";

type Props = {
  item: ContentItem;
  onDelete?: (item: ContentItem) => void;
  /** Opens the product tag editor for this item. */
  onTag?: (item: ContentItem) => void;
};

export function ContentRow({ item, onDelete, onTag }: Props) {
  const meta = [
    item.kind,
    item.visibility,
    item.status && item.status !== "ready" ? item.status : null,
    formatDuration(item.duration_ms) || null,
  ]
    .filter(Boolean)
    .join(" · ");
  const stats = [
    item.view_count != null ? `${formatCount(item.view_count)} views` : null,
    `${formatCount(item.like_count)} likes`,
    `${formatCount(item.comment_count)} comments`,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <View style={styles.row}>
      <RemoteImage compact uri={item.thumbnail_url} style={styles.thumb} />
      <View style={styles.body}>
        <Text variant="bodyStrong" numberOfLines={2}>
          {item.title || "Untitled"}
        </Text>
        <Text variant="caption" color="textSecondary">
          {meta}
        </Text>
        <Text variant="caption" color="textSecondary">
          {stats}
        </Text>
        {item.status === "failed" && item.failure_reason ? (
          <Text variant="caption" color="danger">
            {item.failure_reason}
          </Text>
        ) : null}
      </View>
      {item.can_edit && onTag ? (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`Tag products on ${item.title || "Untitled"}`}
          onPress={() => onTag(item)}
          hitSlop={8}
        >
          <Text color="primary" variant="caption">
            Tag
          </Text>
        </Pressable>
      ) : null}
      {item.can_delete && onDelete ? (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`Delete ${item.title || "Untitled"}`}
          onPress={() => onDelete(item)}
          hitSlop={8}
        >
          <Text color="danger" variant="caption">
            Delete
          </Text>
        </Pressable>
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: spacing.md, paddingVertical: spacing.sm, alignItems: "flex-start" },
  thumb: { width: 96, height: 54, borderRadius: radius.sm, backgroundColor: colors.surfaceAlt },
  body: { flex: 1, gap: 2 },
});
