import { ActivityIndicator, ScrollView, StyleSheet, View } from "react-native";

import { Screen, Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import { ContentRow } from "../components/ContentRow";
import { QueryError } from "../components/QueryError";
import { StatCard } from "../components/StatCard";
import { useDashboard } from "../hooks/useStudio";
import { formatCount, formatWatchTime } from "../lib/format";

export function DashboardScreen() {
  const dash = useDashboard();

  if (dash.isError) {
    return (
      <Screen>
        <QueryError message="Couldn't load your dashboard." onRetry={() => dash.refetch()} />
      </Screen>
    );
  }
  if (!dash.data) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }

  const d = dash.data;
  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        <View style={styles.grid}>
          <StatCard label="Subscribers" value={formatCount(d.subscribers)} />
          <StatCard label="Views · 28 days" value={formatCount(d.last_28_days.views)} />
        </View>
        <View style={styles.grid}>
          <StatCard label="Watch time · 28 days" value={formatWatchTime(d.last_28_days.watch_time_ms)} />
          <StatCard label="Videos" value={formatCount(d.totals.videos)} />
        </View>

        <Text variant="heading">Recent content</Text>
        {d.recent_content.length === 0 ? (
          <Text color="textSecondary">No videos yet</Text>
        ) : (
          d.recent_content.map((item) => <ContentRow key={item.id} item={item} />)
        )}

        <Text variant="heading">Latest comments</Text>
        {d.latest_comments.length === 0 ? (
          <Text color="textSecondary">No comments yet</Text>
        ) : (
          d.latest_comments.map((c) => (
            <View key={c.id} style={styles.comment}>
              <Text variant="bodyStrong">{c.author.username}</Text>
              <Text>{c.body}</Text>
              <Text variant="caption" color="textSecondary">
                on {c.target.title || "Untitled"}
              </Text>
            </View>
          ))
        )}
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  grid: { flexDirection: "row", gap: spacing.md },
  comment: { gap: 2, paddingVertical: spacing.xs },
});
