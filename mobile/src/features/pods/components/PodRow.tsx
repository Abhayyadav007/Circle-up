import { Pressable, StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { RemoteImage } from "@/components/ui/RemoteImage";
import { colors, radius, spacing } from "@/theme";

import type { Pod } from "../api/types";
import { formatUnread, unreadLabel } from "../unread";

export function PodRow({
  pod,
  onPress,
  trailing,
}: {
  pod: Pod;
  onPress: () => void;
  /** Replaces the unread badge (e.g. a Join button on Discover). */
  trailing?: React.ReactNode;
}) {
  const label = unreadLabel(pod.unread_count, pod.mention_count);
  return (
    <Pressable accessibilityRole="button" onPress={onPress} style={styles.row}>
      <RemoteImage uri={pod.icon_url} style={styles.icon} compact />
      <View style={styles.text}>
        <Text variant="bodyStrong" numberOfLines={1}>
          {pod.name}
        </Text>
        <Text variant="caption" color="textSecondary" numberOfLines={1}>
          {pod.member_count} {pod.member_count === 1 ? "member" : "members"}
          {pod.visibility === "private" ? " · Private" : ""}
        </Text>
      </View>
      {trailing ??
        (label ? (
          <View accessibilityLabel={label} style={[styles.badge, pod.mention_count > 0 && styles.mention]}>
            <Text variant="caption" color="textInverse">
              {formatUnread(pod.unread_count || pod.mention_count)}
            </Text>
          </View>
        ) : null)}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", gap: spacing.md, paddingVertical: spacing.sm },
  icon: { width: 48, height: 48, borderRadius: radius.md, overflow: "hidden" },
  text: { flex: 1 },
  badge: { backgroundColor: colors.primary, borderRadius: radius.pill, paddingHorizontal: spacing.sm, minWidth: 24, alignItems: "center" },
  mention: { backgroundColor: colors.danger },
});
