import { Ionicons } from "@expo/vector-icons";
import { Pressable, Share, StyleSheet, View } from "react-native";

import type { VideoDto } from "@/api/types";
import { RemoteImage, Text } from "@/components/ui";
import { SuperlikeButton } from "@/features/wallet/components/SuperlikeButton";
import { SponsoredBar } from "@/features/ads/components/SponsoredBar";
import { ProductChips } from "@/features/stores/components/ProductChips";
import { VideoPlayer } from "@/features/videos/components/VideoPlayer";
import { formatCount } from "@/features/videos/format";
import { useVideoLike } from "@/features/videos/hooks/useVideoLike";
import { useViewTracker } from "@/features/videos/hooks/useViewTracker";
import { colors, spacing } from "@/theme";

/**
 * One full-screen reel. The player is mounted only while `active`; other pages
 * show the thumbnail, so exactly one video is decoding at a time.
 */
export function ReelItem({
  reel,
  active,
  height,
  onOpenComments,
}: {
  reel: VideoDto;
  active: boolean;
  height: number;
  onOpenComments: (reel: VideoDto) => void;
}) {
  const like = useVideoLike(reel.id, { liked: reel.viewer_has_liked, count: reel.like_count });
  const trackView = useViewTracker(reel.id);

  const share = () =>
    Share.share({ message: `${reel.title || "A reel"} by @${reel.author.username} on Circleup` }).catch(
      () => undefined,
    );

  return (
    <View
      style={[styles.page, { height }]}
      // Offscreen pages must not be focusable by screen readers.
      accessibilityElementsHidden={!active}
      importantForAccessibility={active ? "auto" : "no-hide-descendants"}
    >
      {active ? (
        <VideoPlayer
          hlsUrl={reel.hls_url}
          autoplay
          loop
          resizeMode="cover"
          onProgress={trackView}
          style={styles.fill}
        />
      ) : reel.thumbnail_url ? (
        <RemoteImage uri={reel.thumbnail_url} style={styles.fill} />
      ) : null}

      {reel.sponsored ? (
        <View style={styles.sponsored}>
          <SponsoredBar sponsored={reel.sponsored} visible={active} />
        </View>
      ) : null}

      {active ? (
        <View style={styles.chips}>
          <ProductChips target="videos" id={reel.id} light />
        </View>
      ) : null}

      <View style={styles.caption} pointerEvents="none">
        <Text variant="bodyStrong" color="textInverse">
          @{reel.author.username}
        </Text>
        {reel.title ? (
          <Text color="textInverse" numberOfLines={2}>
            {reel.title}
          </Text>
        ) : null}
      </View>

      <View style={styles.rail}>
        <Action
          label={like.liked ? "Unlike reel" : "Like reel"}
          icon={like.liked ? "heart" : "heart-outline"}
          tint={like.liked ? colors.like : colors.textInverse}
          count={like.count}
          onPress={like.toggle}
        />
        <SuperlikeButton contentType="video" contentId={reel.id} inverse />
        <Action
          label="Comments"
          icon="chatbubble-outline"
          count={reel.comment_count}
          onPress={() => onOpenComments(reel)}
        />
        <Action label="Share" icon="paper-plane-outline" onPress={share} />
      </View>
    </View>
  );
}

function Action({
  label,
  icon,
  count,
  tint = colors.textInverse,
  onPress,
}: {
  label: string;
  icon: React.ComponentProps<typeof Ionicons>["name"];
  count?: number;
  tint?: string;
  onPress: () => void;
}) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress} style={styles.action}>
      <Ionicons name={icon} size={30} color={tint} />
      {count != null ? (
        <Text variant="caption" color="textInverse">
          {formatCount(count)}
        </Text>
      ) : null}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  page: { width: "100%", backgroundColor: "#000" },
  fill: { width: "100%", height: "100%", aspectRatio: undefined },
  caption: { position: "absolute", left: spacing.lg, right: 80, bottom: spacing.xxl, gap: spacing.xs },
  sponsored: { position: "absolute", left: spacing.lg, right: spacing.lg, top: 96 },
  chips: { position: "absolute", left: spacing.lg, right: 80, bottom: 150 },
  rail: { position: "absolute", right: spacing.md, bottom: spacing.xxl, gap: spacing.lg, alignItems: "center" },
  action: { alignItems: "center", gap: spacing.xs },
});
