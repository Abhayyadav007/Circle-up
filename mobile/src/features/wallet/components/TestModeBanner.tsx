import { StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { palette, radius, spacing } from "@/theme";

/** Always shown on money screens: nothing here moves real money. */
export function TestModeBanner() {
  return (
    <View accessible accessibilityRole="alert" style={styles.box}>
      <Text variant="caption" style={styles.title}>
        TEST MODE
      </Text>
      <Text variant="caption" style={styles.text}>
        No real money is used. Balances, payments and payouts are simulated.
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  box: {
    backgroundColor: "#FEF3C7",
    borderRadius: radius.md,
    borderWidth: 1,
    borderColor: palette.warning,
    padding: spacing.md,
    gap: 2,
  },
  title: { color: "#92400E", fontWeight: "700" },
  text: { color: "#92400E" },
});
