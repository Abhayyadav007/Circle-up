import { itemKey } from "@/features/ads/lib/itemKey";
import { ActivityIndicator, ScrollView, StyleSheet, View, Pressable } from "react-native";

import type { ApiError } from "@/api/client";
import type { VideoDto } from "@/api/types";
import { Avatar, Button, Screen, Text } from "@/components/ui";
import { useFollow, useProfile } from "@/features/profile/hooks/useProfile";
import type { RootStackScreenProps } from "@/navigation/types";
import { SuperlikeButton } from "@/features/wallet/components/SuperlikeButton";
import { colors, spacing } from "@/theme";

import { ProductChips } from "@/features/stores/components/ProductChips";

import { CommentsSection } from "../components/CommentsSection";
import { VideoCard } from "../components/VideoCard";
import { VideoPlayer } from "../components/VideoPlayer";
import { formatCount } from "../format";
import { useUpNext, useVideo } from "../hooks/useVideos";
import { useVideoLike } from "../hooks/useVideoLike";
import { useViewTracker } from "../hooks/useViewTracker";

export function WatchScreen({ route, navigation }: RootStackScreenProps<"Watch">) {
  const { videoId } = route.params;
  const q = useVideo(videoId);

  if (q.isLoading) {
    return (
      <Screen style={styles.center}>
        <ActivityIndicator color={colors.primary} />
      </Screen>
    );
  }

  if (q.isError || !q.data) {
    const notFound = (q.error as unknown as ApiError | null)?.status === 404;
    return (
      <Screen style={styles.center}>
        <Text variant="heading">{notFound ? "Video not found" : "Couldn't load this video."}</Text>
        {notFound ? null : (
          <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => q.refetch()} />
        )}
      </Screen>
    );
  }

  return (
    <WatchContent
      video={q.data}
      onOpenVideo={(id) => navigation.push("Watch", { videoId: id })}
      onOpenProfile={(username) => navigation.navigate("UserProfile", { username })}
    />
  );
}

function WatchContent({
  video,
  onOpenVideo,
  onOpenProfile,
}: {
  video: VideoDto;
  onOpenVideo: (id: string) => void;
  onOpenProfile: (username: string) => void;
}) {
  const like = useVideoLike(video.id, { liked: video.viewer_has_liked, count: video.like_count });
  const trackView = useViewTracker(video.id);
  const upNext = useUpNext(video.id);

  return (
    <Screen padded={false} edges={["bottom"]}>
      <ScrollView>
        <Playback video={video} onProgress={trackView} />
        <View style={styles.body}>
          <Text variant="title">{video.title}</Text>
          <Text variant="caption" color="textSecondary">
            {formatCount(video.view_count)} views
          </Text>

          <ProductChips target="videos" id={video.id} />

          <View style={styles.actions}>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={like.liked ? "Unlike" : "Like"}
              onPress={like.toggle}
              style={styles.like}
            >
              <Text variant="bodyStrong" style={{ color: like.liked ? colors.like : colors.textPrimary }}>
                {like.liked ? "♥" : "♡"}
              </Text>
              <Text variant="bodyStrong">{like.count}</Text>
            </Pressable>
            <SuperlikeButton contentType="video" contentId={video.id} />
          </View>

          <AuthorRow video={video} onOpenProfile={onOpenProfile} />

          {video.description ? <Text>{video.description}</Text> : null}

          <CommentsSection videoId={video.id} />

          {upNext.videos.length > 0 ? (
            <View style={styles.upNext}>
              <Text variant="heading">Up next</Text>
              {upNext.videos.map((v) => (
                <VideoCard
                  key={itemKey(v)}
                  video={v}
                  onPress={() => onOpenVideo(v.id)}
                  onPressAuthor={onOpenProfile}
                />
              ))}
            </View>
          ) : null}
        </View>
      </ScrollView>
    </Screen>
  );
}

function Playback({
  video,
  onProgress,
}: {
  video: VideoDto;
  onProgress: React.ComponentProps<typeof VideoPlayer>["onProgress"];
}) {
  if (video.status === "ready") {
    return <VideoPlayer hlsUrl={video.hls_url} autoplay onProgress={onProgress} />;
  }
  const message =
    video.status === "failed"
      ? "This video couldn't be processed."
      : "This video is still processing. Check back soon.";
  return (
    <View style={styles.notReady}>
      <Text color="textInverse">{message}</Text>
    </View>
  );
}

function AuthorRow({
  video,
  onOpenProfile,
}: {
  video: VideoDto;
  onOpenProfile: (username: string) => void;
}) {
  const { author } = video;
  const profile = useProfile(author.username);
  const { follow, unfollow } = useFollow(author.username);
  const following = profile.data?.is_following === true;
  const showSubscribe = profile.data != null && !profile.data.is_me;

  return (
    <View style={styles.author}>
      <Pressable style={styles.authorInfo} onPress={() => onOpenProfile(author.username)}>
        <Avatar uri={author.avatar_url} name={author.username} size={40} />
        <Text variant="bodyStrong">{author.display_name ?? author.username}</Text>
      </Pressable>
      {showSubscribe ? (
        <Button
          label={following ? "Subscribed" : "Subscribe"}
          variant={following ? "secondary" : "primary"}
          fullWidth={false}
          loading={follow.isPending || unfollow.isPending}
          onPress={() => (following ? unfollow.mutate() : follow.mutate())}
        />
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  body: { padding: spacing.lg, gap: spacing.md },
  actions: { flexDirection: "row", gap: spacing.lg },
  like: { flexDirection: "row", gap: spacing.xs, alignItems: "center" },
  author: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
  authorInfo: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
  upNext: { gap: spacing.lg, marginTop: spacing.md },
  notReady: {
    width: "100%",
    aspectRatio: 16 / 9,
    backgroundColor: colors.textPrimary,
    alignItems: "center",
    justifyContent: "center",
    padding: spacing.lg,
  },
});
