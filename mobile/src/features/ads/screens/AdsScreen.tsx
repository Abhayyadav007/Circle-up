import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useState } from "react";
import { ActivityIndicator, FlatList, Pressable, StyleSheet, View } from "react-native";

import { Button, Card, Screen, Text } from "@/components/ui";
import { QueryError } from "@/features/studio/components/QueryError";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { useAdsMutations, useCampaigns, useCredits } from "../hooks/useAds";
import { deliveryLabel } from "../lib/delivery";
import { formatCredits } from "../lib/metrics";

const GRANT = 1000;
const messageOf = (e: unknown) =>
  e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : "Something went wrong.";

/** Studio > Ads: test-credit balance, campaigns with pause/resume, entry to create and stats. */
export function AdsScreen() {
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const credits = useCredits();
  const campaigns = useCampaigns();
  const { update, grant } = useAdsMutations();
  const [error, setError] = useState<string | null>(null);

  function toggle(id: string, paused: boolean) {
    setError(null);
    update.mutate({ id, input: { status: paused ? "active" : "paused" } }, { onError: (e) => setError(messageOf(e)) });
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={campaigns.campaigns}
        keyExtractor={(c) => c.id}
        contentContainerStyle={styles.list}
        ListHeaderComponent={
          <View style={styles.header}>
            <Card style={styles.balance}>
              <Text variant="caption" color="textSecondary">
                Test credits (not real money)
              </Text>
              <Text variant="title">{credits.data ? formatCredits(credits.data.balance) : "…"}</Text>
              {credits.data?.grants_enabled ? (
                <Button
                  label={`Add ${GRANT.toLocaleString("en-US")} test credits`}
                  accessibilityLabel={`Add ${GRANT.toLocaleString("en-US")} test credits`}
                  variant="secondary"
                  fullWidth={false}
                  loading={grant.isPending}
                  onPress={() => grant.mutate(GRANT, { onError: (e) => setError(messageOf(e)) })}
                />
              ) : null}
            </Card>
            {error ? (
              <Text variant="caption" color="danger">
                {error}
              </Text>
            ) : null}
            <Button label="New campaign" accessibilityLabel="New campaign" onPress={() => nav?.navigate("StudioCreateCampaign")} />
            <Text variant="heading">Campaigns</Text>
          </View>
        }
        renderItem={({ item }) => {
          const paused = item.status === "paused";
          return (
            <Pressable
              accessibilityRole="button"
              style={styles.row}
              onPress={() => nav?.navigate("StudioCampaignStats", { campaignId: item.id })}
            >
              <View style={styles.grow}>
                <Text variant="bodyStrong">{item.name}</Text>
                <Text variant="caption" color="textSecondary">
                  {`${deliveryLabel(item.delivery)} · ${item.spent_total.toLocaleString("en-US")} / ${formatCredits(item.total_budget)}`}
                </Text>
              </View>
              {item.status === "archived" ? null : (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={`${paused ? "Resume" : "Pause"} ${item.name}`}
                  hitSlop={8}
                  onPress={() => toggle(item.id, paused)}
                >
                  <Text color="primary" variant="caption">
                    {paused ? "Resume" : "Pause"}
                  </Text>
                </Pressable>
              )}
            </Pressable>
          );
        }}
        onEndReached={() => campaigns.hasNextPage && campaigns.fetchNextPage()}
        ListEmptyComponent={
          campaigns.isError ? (
            <QueryError message="Couldn't load your campaigns." onRetry={() => campaigns.refetch()} />
          ) : campaigns.isLoading ? (
            <ActivityIndicator color={colors.primary} />
          ) : (
            <Text color="textSecondary">No campaigns yet.</Text>
          )
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  header: { gap: spacing.md, marginBottom: spacing.md },
  balance: { gap: spacing.sm },
  row: { flexDirection: "row", alignItems: "center", gap: spacing.md, paddingVertical: spacing.md, borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: colors.border },
  grow: { flex: 1, gap: 2 },
});
