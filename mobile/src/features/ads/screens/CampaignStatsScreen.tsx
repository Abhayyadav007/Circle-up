import { useState } from "react";
import { ActivityIndicator, ScrollView, StyleSheet, useWindowDimensions, View } from "react-native";

import { Screen, Text } from "@/components/ui";
import { FilterChips } from "@/features/studio/components/FilterChips";
import { LineChart } from "@/features/studio/components/LineChart";
import { QueryError } from "@/features/studio/components/QueryError";
import { StatCard } from "@/features/studio/components/StatCard";
import { formatCount } from "@/features/studio/lib/format";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import type { StatsRange } from "../api/types";
import { useCampaign, useCampaignStats } from "../hooks/useAds";
import { deliveryLabel } from "../lib/delivery";
import { ctr, formatCredits, formatCtr } from "../lib/metrics";

const RANGES = [
  { value: "7d" as const, label: "7 days" },
  { value: "28d" as const, label: "28 days" },
  { value: "90d" as const, label: "90 days" },
];

/** Per-campaign stats: totals, CTR (never NaN) and a daily impressions chart. */
export function CampaignStatsScreen({ route }: RootStackScreenProps<"StudioCampaignStats">) {
  const { campaignId } = route.params;
  const [range, setRange] = useState<StatsRange>("28d");
  const stats = useCampaignStats(campaignId, range);
  const campaign = useCampaign(campaignId).data;
  const { width } = useWindowDimensions();
  const data = stats.data;

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        {campaign ? (
          <View>
            <Text variant="title">{campaign.name}</Text>
            <Text variant="caption" color="textSecondary">
              {deliveryLabel(campaign.delivery)}
            </Text>
          </View>
        ) : null}
        <FilterChips options={RANGES} selected={range} onSelect={(r) => r && setRange(r)} />

        {stats.isError ? (
          <QueryError message="Couldn't load stats." onRetry={() => stats.refetch()} />
        ) : !data ? (
          <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
        ) : (
          <>
            <View style={styles.grid}>
              <StatCard label="Impressions" value={formatCount(data.totals.impressions)} />
              <StatCard label="Clicks" value={formatCount(data.totals.clicks)} />
            </View>
            <View style={styles.grid}>
              {/* Recomputed client-side so a missing/odd server ratio can never show NaN. */}
              <StatCard label="CTR" value={formatCtr(ctr(data.totals.clicks, data.totals.impressions))} />
              <StatCard label="Spend" value={formatCredits(data.totals.spend)} />
            </View>
            <Text variant="heading">Impressions per day</Text>
            <LineChart
              data={data.days.map((d) => ({ date: d.day, value: d.impressions }))}
              width={width - spacing.lg * 2}
              height={140}
              accessibilityLabel="Impressions per day"
            />
          </>
        )}
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  grid: { flexDirection: "row", gap: spacing.md },
});
