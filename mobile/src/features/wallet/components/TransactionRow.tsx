import { StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { spacing } from "@/theme";

import type { WalletTransaction } from "../api/types";
import { formatMoney, formatSigned } from "../lib/money";

export function TransactionRow({ tx }: { tx: WalletTransaction }) {
  return (
    <View style={styles.row}>
      <View style={styles.main}>
        <Text variant="bodyStrong" numberOfLines={2}>
          {tx.memo || tx.kind}
        </Text>
        <Text variant="caption" color="textSecondary">
          {new Date(tx.created_at).toLocaleString()}
        </Text>
      </View>
      <View style={styles.amount}>
        <Text variant="bodyStrong" color={tx.amount_minor < 0 ? "textPrimary" : "success"}>
          {formatSigned(tx.amount_minor, tx.currency)}
        </Text>
        <Text variant="caption" color="textSecondary">
          Balance {formatMoney(tx.balance_after_minor, tx.currency)}
        </Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", justifyContent: "space-between", gap: spacing.md, paddingVertical: spacing.sm },
  main: { flex: 1, gap: 2 },
  amount: { alignItems: "flex-end", gap: 2 },
});
