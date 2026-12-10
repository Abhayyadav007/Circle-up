import { useNavigation } from "@react-navigation/native";
import { ActivityIndicator, ScrollView, StyleSheet } from "react-native";

import { Button, Card, Screen, Text } from "@/components/ui";
import { QueryError } from "@/features/studio/components/QueryError";
import { colors, spacing } from "@/theme";

import { TestModeBanner } from "../components/TestModeBanner";
import { useWallet } from "../hooks/useWallet";
import { formatMoney } from "../lib/money";

export function WalletScreen() {
  const nav = useNavigation();
  const go = (name: string) => nav.navigate(name as never);
  const wallet = useWallet();
  const w = wallet.data;

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        <TestModeBanner />
        {wallet.isError ? (
          <QueryError message="Couldn't load your wallet." onRetry={() => wallet.refetch()} />
        ) : !w ? (
          <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xl }} />
        ) : (
          <Card style={styles.balance}>
            <Text variant="caption" color="textSecondary">
              Balance
            </Text>
            <Text variant="display" accessibilityLabel="Wallet balance">
              {formatMoney(w.balance_minor, w.currency)}
            </Text>
            {w.earnings_balance_minor > 0 ? (
              <Text color="textSecondary">Earnings: {formatMoney(w.earnings_balance_minor, w.currency)}</Text>
            ) : null}
            {w.pending_payout_minor > 0 ? (
              <Text color="textSecondary">Pending payout: {formatMoney(w.pending_payout_minor, w.currency)}</Text>
            ) : null}
          </Card>
        )}
        <Button label="Top up" onPress={() => go("TopUp")} />
        <Button label="Linked wallets" variant="outline" onPress={() => go("LinkedWallets")} />
        <Button label="Transactions" variant="outline" onPress={() => go("Transactions")} />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  balance: { gap: spacing.xs },
});
