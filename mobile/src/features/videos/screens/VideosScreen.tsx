import { itemKey } from "@/features/ads/lib/itemKey";
import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useState } from "react";
import { ActivityIndicator, FlatList, RefreshControl, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import { LiveShelf } from "@/features/live/components/LiveShelf";
import { useLiveNow } from "@/features/live/hooks/useLive";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { ReelsShelf } from "../components/ReelsShelf";
import { VideoCard } from "../components/VideoCard";
import { useReelsShelf, useVideoGrid } from "../hooks/useVideos";

/** Videos tab: reels shelf on top, then the long-video grid. */
export function VideosScreen() {
  const nav = useNavigation<NativeStackNavigationProp<RootStackParamList>>();
  const [draft, setDraft] = useState("");
  const [q, setQ] = useState("");
  const grid = useVideoGrid(q);
  const shelf = useReelsShelf();
  const live = useLiveNow();

  if (grid.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }

  if (grid.isError) {
    return (
      <Screen style={styles.center}>
        <Text color="textSecondary">Couldn't load videos.</Text>
        <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => grid.refetch()} />
      </Screen>
    );
  }

  return (
    <Screen padded={false}>
      <FlatList
        testID="videos-list"
        data={grid.videos}
        keyExtractor={itemKey}
        contentContainerStyle={styles.list}
        ItemSeparatorComponent={() => <View style={{ height: spacing.lg }} />}
        ListHeaderComponent={
          <View style={styles.header}>
            <View style={styles.search}>
              <Input
                placeholder="Search videos"
                value={draft}
                onChangeText={setDraft}
                returnKeyType="search"
                onSubmitEditing={() => setQ(draft.trim())}
              />
            </View>
            {q === "" ? <LiveShelf streams={live.streams} onOpen={(streamId) => nav.navigate("LiveWatch", { streamId })} /> : null}
            {q === "" ? <ReelsShelf reels={shelf.reels} onOpenReel={(startId) => nav.navigate("Reels", { startId })} /> : null}
          </View>
        }
        renderItem={({ item }) => (
          <View style={styles.card}>
            <VideoCard
              video={item}
              onPress={(v) => nav.navigate("Watch", { videoId: v.id })}
              onPressAuthor={(username) => nav.navigate("UserProfile", { username })}
            />
          </View>
        )}
        refreshControl={
          <RefreshControl refreshing={grid.isRefetching} onRefresh={grid.refetch} tintColor={colors.primary} />
        }
        onEndReachedThreshold={0.5}
        onEndReached={() => grid.hasNextPage && !grid.isFetchingNextPage && grid.fetchNextPage()}
        ListEmptyComponent={
          <Text variant="body" color="textSecondary" style={styles.empty}>
            {q ? `No videos match "${q}".` : "No videos yet."}
          </Text>
        }
        ListFooterComponent={grid.isFetchingNextPage ? <ActivityIndicator color={colors.primary} /> : null}
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { paddingVertical: spacing.md },
  header: { gap: spacing.md, marginBottom: spacing.lg },
  search: { paddingHorizontal: spacing.lg },
  card: { paddingHorizontal: spacing.lg },
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  empty: { textAlign: "center", marginTop: spacing.xxl },
});
