import { itemKey } from "@/features/ads/lib/itemKey";
import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { ActivityIndicator, FlatList, RefreshControl, StyleSheet, View } from "react-native";

import { isVideoItem } from "@/api/types";
import { Button, Screen, Text } from "@/components/ui";
import { PostCard } from "@/features/feed/components/PostCard";
import { VideoCard } from "@/features/videos/components/VideoCard";
import { useFeed } from "@/features/feed/hooks/useFeed";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

export function FeedScreen() {
  const nav = useNavigation<NativeStackNavigationProp<RootStackParamList>>();
  const feed = useFeed("home");

  if (feed.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }

  if (feed.isError) {
    return (
      <Screen style={styles.center}>
        <Text color="textSecondary">Couldn't load your feed.</Text>
        <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => feed.refetch()} />
      </Screen>
    );
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={feed.items}
        keyExtractor={(item) => `${isVideoItem(item) ? item.kind : "post"}:${itemKey(item)}`}
        contentContainerStyle={styles.list}
        ItemSeparatorComponent={() => <View style={{ height: spacing.lg }} />}
        renderItem={({ item }) =>
          isVideoItem(item) ? (
            <VideoCard
              video={item}
              onPress={(v) =>
                v.kind === "reel" ? nav.navigate("Reels", { startId: v.id }) : nav.navigate("Watch", { videoId: v.id })
              }
              onPressAuthor={(username) => nav.navigate("UserProfile", { username })}
            />
          ) : (
            <PostCard
              post={item}
              onPressComments={() => nav.navigate("PostDetail", { postId: item.id })}
              onPressAuthor={() => nav.navigate("UserProfile", { username: item.author.username })}
            />
          )
        }
        refreshControl={
          <RefreshControl refreshing={feed.isRefetching} onRefresh={feed.refetch} tintColor={colors.primary} />
        }
        onEndReachedThreshold={0.5}
        onEndReached={() => feed.hasNextPage && feed.fetchNextPage()}
        ListEmptyComponent={
          <Text variant="body" color="textSecondary" style={styles.empty}>
            Your feed is quiet. Follow some people or share your first post.
          </Text>
        }
        ListFooterComponent={
          feed.isFetchingNextPage ? <ActivityIndicator color={colors.primary} /> : null
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  empty: { textAlign: "center", marginTop: spacing.xxl },
});
