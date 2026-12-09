import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useState } from "react";
import { ActivityIndicator, FlatList, Pressable, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { QueryError } from "@/features/studio/components/QueryError";
import { colors, radius, spacing } from "@/theme";

import type { Pod } from "../api/types";
import { PodRow } from "../components/PodRow";
import { useDiscoverPods, useJoinPod, useMyPods } from "../hooks/usePods";

type Mode = "mine" | "discover";

/** Pods tab: my pods, discover public pods, create / join with code. */
export function PodsScreen() {
  const nav = useNavigation<NativeStackNavigationProp<RootStackParamList>>();
  const [mode, setMode] = useState<Mode>("mine");
  const [draft, setDraft] = useState("");
  const [search, setSearch] = useState("");
  const mine = useMyPods();
  const discover = useDiscoverPods(search, mode === "discover");
  const join = useJoinPod();
  const [joinError, setJoinError] = useState<string | null>(null);

  const list = mode === "mine" ? mine : discover;
  const open = (p: Pod) => nav.navigate("Pod", { podId: p.id });

  const joinPod = (p: Pod) => {
    setJoinError(null);
    join.mutate(p.id, {
      onSuccess: () => nav.navigate("Pod", { podId: p.id }),
      onError: (e) => setJoinError((e as { message?: string }).message ?? "Couldn't join this pod"),
    });
  };

  return (
    <Screen padded={false}>
      <View style={styles.header}>
        <View style={styles.tabs}>
          {(["mine", "discover"] as const).map((m) => (
            <Pressable key={m} onPress={() => setMode(m)} style={[styles.tab, mode === m && styles.tabOn]} accessibilityRole="tab">
              <Text variant="bodyStrong" color={mode === m ? "textInverse" : "textPrimary"}>
                {m === "mine" ? "My pods" : "Discover"}
              </Text>
            </Pressable>
          ))}
        </View>
        <View style={styles.actions}>
          <Button label="Join with code" accessibilityLabel="Join with code" variant="outline" fullWidth={false} onPress={() => nav.navigate("PodJoin")} />
          <Button label="New" accessibilityLabel="Create pod" fullWidth={false} onPress={() => nav.navigate("PodCreate")} />
        </View>
        {mode === "discover" ? (
          <Input placeholder="Search pods" value={draft} onChangeText={setDraft} returnKeyType="search" onSubmitEditing={() => setSearch(draft.trim())} />
        ) : null}
        {joinError ? <Text color="danger">{joinError}</Text> : null}
      </View>

      {list.isLoading ? (
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      ) : list.isError ? (
        <QueryError message={mode === "mine" ? "Couldn't load your pods." : "Couldn't load pods."} onRetry={() => list.refetch()} />
      ) : (
        <FlatList
          data={list.pods}
          keyExtractor={(p) => p.id}
          contentContainerStyle={styles.list}
          renderItem={({ item }) => (
            <PodRow
              pod={item}
              onPress={() => open(item)}
              trailing={
                mode === "discover" ? (
                  item.is_member ? (
                    <Text variant="caption" color="textSecondary">
                      Joined
                    </Text>
                  ) : (
                    <Button label="Join" accessibilityLabel={`Join ${item.name}`} fullWidth={false} loading={join.isPending && join.variables === item.id} onPress={() => joinPod(item)} />
                  )
                ) : undefined
              }
            />
          )}
          onEndReachedThreshold={0.5}
          onEndReached={() => list.hasNextPage && !list.isFetchingNextPage && list.fetchNextPage()}
          ListEmptyComponent={
            <Text color="textSecondary" style={styles.empty}>
              {mode === "mine" ? "You haven't joined any pods yet." : search ? `No pods match "${search}".` : "No public pods yet."}
            </Text>
          }
          ListFooterComponent={list.isFetchingNextPage ? <ActivityIndicator color={colors.primary} /> : null}
        />
      )}
    </Screen>
  );
}

const styles = StyleSheet.create({
  header: { padding: spacing.lg, gap: spacing.md },
  tabs: { flexDirection: "row", gap: spacing.sm },
  tab: { paddingHorizontal: spacing.lg, paddingVertical: spacing.sm, borderRadius: radius.pill, backgroundColor: colors.surfaceAlt },
  tabOn: { backgroundColor: colors.primary },
  actions: { flexDirection: "row", gap: spacing.sm },
  list: { paddingHorizontal: spacing.lg },
  empty: { textAlign: "center", marginTop: spacing.xxl },
});
