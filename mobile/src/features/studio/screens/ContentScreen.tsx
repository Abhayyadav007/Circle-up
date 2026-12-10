import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useState } from "react";
import { ActivityIndicator, Alert, FlatList, StyleSheet, View } from "react-native";

import { Button, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import type { ContentItem, ContentKind, Visibility } from "../api/types";
import { ContentRow } from "../components/ContentRow";
import { FilterChips } from "../components/FilterChips";
import { QueryError } from "../components/QueryError";
import { useContent, useDeleteContent } from "../hooks/useStudio";

const KINDS = [
  { value: undefined, label: "All" },
  { value: "video" as const, label: "Videos" },
  { value: "reel" as const, label: "Reels" },
  { value: "post" as const, label: "Posts" },
];
const VISIBILITIES = [
  { value: undefined, label: "Any visibility" },
  { value: "public" as const, label: "Public" },
  { value: "unlisted" as const, label: "Unlisted" },
  { value: "private" as const, label: "Private" },
];

export function ContentScreen() {
  const [kind, setKind] = useState<ContentKind | undefined>();
  const [visibility, setVisibility] = useState<Visibility | undefined>();
  const content = useContent({ kind, visibility });
  const remove = useDeleteContent();
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;

  function confirmDelete(item: ContentItem) {
    Alert.alert("Delete permanently?", item.title || "Untitled", [
      { text: "Cancel", style: "cancel" },
      { text: "Delete", style: "destructive", onPress: () => remove.mutate(item) },
    ]);
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={content.items}
        keyExtractor={(i) => i.id}
        contentContainerStyle={styles.list}
        ListHeaderComponent={
          <View style={styles.filters}>
            <FilterChips options={KINDS} selected={kind} onSelect={setKind} />
            <FilterChips options={VISIBILITIES} selected={visibility} onSelect={setVisibility} />
          </View>
        }
        renderItem={({ item }) => (
          <ContentRow
            item={item}
            onDelete={confirmDelete}
            onTag={(i) =>
              nav?.navigate("StudioTagProducts", {
                target: i.kind === "post" ? "posts" : "videos",
                id: i.id,
                title: i.title,
              })
            }
          />
        )}
        ListEmptyComponent={
          content.isError ? (
            <QueryError message="Couldn't load your content." onRetry={() => content.refetch()} />
          ) : content.isLoading ? (
            <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
          ) : (
            <Text color="textSecondary" style={styles.empty}>
              Nothing here yet
            </Text>
          )
        }
        ListFooterComponent={
          content.hasNextPage ? (
            <Button
              label="Load more"
              variant="ghost"
              loading={content.isFetchingNextPage}
              onPress={() => content.fetchNextPage()}
            />
          ) : null
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  filters: { gap: spacing.sm, marginBottom: spacing.md },
  empty: { textAlign: "center", marginTop: spacing.xxl },
});
