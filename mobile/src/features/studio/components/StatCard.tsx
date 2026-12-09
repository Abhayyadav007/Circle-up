import { StyleSheet } from "react-native";

import { Card, Text } from "@/components/ui";
import { spacing } from "@/theme";

export function StatCard({ label, value }: { label: string; value: string }) {
  return (
    <Card style={styles.card}>
      <Text variant="caption" color="textSecondary">
        {label}
      </Text>
      <Text variant="title" accessibilityLabel={`${label} value`}>
        {value}
      </Text>
    </Card>
  );
}

const styles = StyleSheet.create({ card: { flex: 1, gap: spacing.xs } });
