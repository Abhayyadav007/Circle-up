import { itemKey } from "@/features/ads/lib/itemKey";
import { Ionicons } from "@expo/vector-icons";
import { useEffect, useState } from "react";
import {
  ActivityIndicator,
  FlatList,
  Modal,
  Pressable,
  StyleSheet,
  useWindowDimensions,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";

import type { VideoDto } from "@/api/types";
import { Button, Text } from "@/components/ui";
import { CommentsSection } from "@/features/videos/components/CommentsSection";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import { ReelItem } from "../components/ReelItem";
import { useReels } from "../hooks/useReels";
import { activeIndexFromOffset, shouldLoadMore, startIndexFor } from "../pager";

/** Full-screen vertical reels pager. Route param `startId` picks the first reel. */
export function ReelsScreen({ route, navigation }: RootStackScreenProps<"Reels">) {
  const q = useReels();
  const back = <BackButton onPress={() => navigation.goBack()} />;

  if (q.isLoading) {
    return (
      <View style={styles.root}>
        <ActivityIndicator color={colors.textInverse} style={styles.fill} />
        {back}
      </View>
    );
  }

  if (q.isError) {
    return (
      <View style={[styles.root, styles.center]}>
        <Text color="textInverse">Couldn't load reels.</Text>
        <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => q.refetch()} />
        {back}
      </View>
    );
  }

  if (q.reels.length === 0) {
    return (
      <View style={[styles.root, styles.center]}>
        <Text color="textInverse">No reels yet.</Text>
        {back}
      </View>
    );
  }

  // Mounted only once reels exist so the start position is computed from real data.
  return (
    <View style={styles.root}>
      <Pager
        reels={q.reels}
        startId={route.params?.startId}
        hasNextPage={!!q.hasNextPage}
        isFetchingNextPage={q.isFetchingNextPage}
        fetchNextPage={() => q.fetchNextPage()}
      />
      {back}
    </View>
  );
}

function BackButton({ onPress }: { onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel="Back" onPress={onPress} style={styles.back}>
      <Ionicons name="chevron-back" size={28} color={colors.textInverse} />
    </Pressable>
  );
}

function Pager({
  reels,
  startId,
  hasNextPage,
  isFetchingNextPage,
  fetchNextPage,
}: {
  reels: VideoDto[];
  startId?: string;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => void;
}) {
  const { height } = useWindowDimensions();
  const [startIndex] = useState(() => startIndexFor(reels, startId));
  const [activeIndex, setActiveIndex] = useState<number | null>(null);
  const [commentsFor, setCommentsFor] = useState<VideoDto | null>(null);

  const count = reels.length;
  // Until the user swipes, the active reel is the one we scrolled to on open.
  const active = activeIndex ?? startIndex;

  useEffect(() => {
    if (!isFetchingNextPage && shouldLoadMore(active, count, hasNextPage)) fetchNextPage();
  }, [active, count, hasNextPage, isFetchingNextPage, fetchNextPage]);

  const onSettled = (e: NativeSyntheticEvent<NativeScrollEvent>) =>
    setActiveIndex(activeIndexFromOffset(e.nativeEvent.contentOffset.y, height, count));

  return (
    <>
      <FlatList
        testID="reels-list"
        data={reels}
        keyExtractor={itemKey}
        pagingEnabled
        showsVerticalScrollIndicator={false}
        decelerationRate="fast"
        initialScrollIndex={startIndex}
        getItemLayout={(_, index) => ({ length: height, offset: height * index, index })}
        windowSize={3}
        maxToRenderPerBatch={2}
        removeClippedSubviews
        onMomentumScrollEnd={onSettled}
        renderItem={({ item, index }) => (
          <ReelItem reel={item} active={index === active} height={height} onOpenComments={setCommentsFor} />
        )}
      />

      <Modal visible={commentsFor != null} animationType="slide" transparent onRequestClose={() => setCommentsFor(null)}>
        <View style={styles.sheetBackdrop}>
          <View style={styles.sheet}>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Close comments"
              onPress={() => setCommentsFor(null)}
              style={styles.close}
            >
              <Ionicons name="close" size={24} color={colors.textPrimary} />
            </Pressable>
            {commentsFor ? <CommentsSection videoId={commentsFor.id} /> : null}
          </View>
        </View>
      </Modal>
    </>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1, backgroundColor: "#000" },
  fill: { flex: 1 },
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  back: { position: "absolute", top: spacing.xxxl, left: spacing.md, padding: spacing.xs },
  sheetBackdrop: { flex: 1, justifyContent: "flex-end", backgroundColor: "rgba(0,0,0,0.4)" },
  sheet: {
    maxHeight: "75%",
    minHeight: "40%",
    backgroundColor: colors.background,
    borderTopLeftRadius: radius.lg,
    borderTopRightRadius: radius.lg,
    padding: spacing.lg,
  },
  close: { alignSelf: "flex-end" },
});
