import { ActivityIndicator, Alert, FlatList, Pressable, StyleSheet, View } from "react-native";

import { Avatar, Button, Screen, Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import type { StudioComment } from "../api/types";
import { QueryError } from "../components/QueryError";
import { useDeleteComment, useStudioComments } from "../hooks/useStudio";

export function CommentsScreen() {
  const comments = useStudioComments();
  const remove = useDeleteComment();

  function confirmDelete(c: StudioComment) {
    Alert.alert("Delete comment?", c.body, [
      { text: "Cancel", style: "cancel" },
      { text: "Delete", style: "destructive", onPress: () => remove.mutate(c.id) },
    ]);
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={comments.items}
        keyExtractor={(c) => c.id}
        contentContainerStyle={styles.list}
        renderItem={({ item }) => (
          <View style={styles.row}>
            <Avatar uri={item.author.avatar_url} name={item.author.username} size={36} />
            <View style={styles.body}>
              <Text variant="bodyStrong">{item.author.username}</Text>
              <Text>{item.body}</Text>
              <Text variant="caption" color="textSecondary">
                on {item.target.title || "Untitled"}
              </Text>
            </View>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Delete comment"
              onPress={() => confirmDelete(item)}
              hitSlop={8}
            >
              <Text variant="caption" color="danger">
                Delete
              </Text>
            </Pressable>
          </View>
        )}
        ListEmptyComponent={
          comments.isError ? (
            <QueryError message="Couldn't load comments." onRetry={() => comments.refetch()} />
          ) : comments.isLoading ? (
            <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
          ) : (
            <Text color="textSecondary" style={styles.empty}>
              No comments yet
            </Text>
          )
        }
        ListFooterComponent={
          comments.hasNextPage ? (
            <Button label="Load more" variant="ghost" onPress={() => comments.fetchNextPage()} />
          ) : null
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  row: { flexDirection: "row", gap: spacing.md, paddingVertical: spacing.sm },
  body: { flex: 1, gap: 2 },
  empty: { textAlign: "center", marginTop: spacing.xxl },
});
