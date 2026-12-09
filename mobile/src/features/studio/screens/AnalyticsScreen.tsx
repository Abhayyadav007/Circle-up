import { useState } from "react";
import { ActivityIndicator, ScrollView, StyleSheet, useWindowDimensions, View } from "react-native";

import { Screen, Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import type { AnalyticsRange } from "../api/types";
import { FilterChips } from "../components/FilterChips";
import { LineChart } from "../components/LineChart";
import { QueryError } from "../components/QueryError";
import { StatCard } from "../components/StatCard";
import { useAnalytics } from "../hooks/useStudio";
import { formatCount, formatWatchTime } from "../lib/format";

const RANGES = [
  { value: "7d" as const, label: "7 days" },
  { value: "28d" as const, label: "28 days" },
  { value: "90d" as const, label: "90 days" },
];

export function AnalyticsScreen() {
  const [range, setRange] = useState<AnalyticsRange>("28d");
  const analytics = useAnalytics(range);
  const { width } = useWindowDimensions();

  const data = analytics.data;
  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        <FilterChips options={RANGES} selected={range} onSelect={(r) => r && setRange(r)} />

        {analytics.isError ? (
          <QueryError message="Couldn't load analytics." onRetry={() => analytics.refetch()} />
        ) : !data ? (
          <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
        ) : (
          <>
            <View style={styles.grid}>
              <StatCard label="Views" value={formatCount(data.totals.views)} />
              <StatCard label="Watch time" value={formatWatchTime(data.totals.watch_time_ms)} />
            </View>
            <StatCard label="Subscribers gained" value={formatCount(data.totals.subscribers_gained)} />

            <Text variant="heading">Views over time</Text>
            <LineChart
              data={data.series.map((s) => ({ date: s.date, value: s.views }))}
              width={width - spacing.lg * 2}
              height={140}
              accessibilityLabel="Views over time"
            />

            <Text variant="heading">Top content</Text>
            {data.top_content.length === 0 ? (
              <Text color="textSecondary">No top content yet</Text>
            ) : (
              data.top_content.map((t) => (
                <View key={t.id} style={styles.top}>
                  <Text variant="bodyStrong" numberOfLines={1}>
                    {t.title || "Untitled"}
                  </Text>
                  <Text variant="caption" color="textSecondary">
                    {formatCount(t.views)} views · {formatWatchTime(t.watch_time_ms)}
                  </Text>
                </View>
              ))
            )}
          </>
        )}
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  grid: { flexDirection: "row", gap: spacing.md },
  top: { gap: 2, paddingVertical: spacing.xs },
});
