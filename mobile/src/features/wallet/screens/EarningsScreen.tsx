import { useMutation } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { ActivityIndicator, ScrollView, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import { QueryError } from "@/features/studio/components/QueryError";
import { StatCard } from "@/features/studio/components/StatCard";
import { colors, spacing } from "@/theme";

import { walletApi } from "../api/walletApi";
import { TestModeBanner } from "../components/TestModeBanner";
import { TransactionRow } from "../components/TransactionRow";
import {
  useEarnings,
  useEarningsContent,
  useEarningsHistory,
  useInvalidateWallet,
  usePayouts,
} from "../hooks/useWallet";
import { errorMessage } from "../lib/errors";
import { IntentKey } from "../lib/idempotency";
import { formatMoney, parseAmountToMinor } from "../lib/money";

const MIN_PAYOUT_MINOR = 10_000;

export function EarningsScreen() {
  const summary = useEarnings();
  const content = useEarningsContent();
  const history = useEarningsHistory();
  const payouts = usePayouts();
  const invalidate = useInvalidateWallet();

  const [amount, setAmount] = useState("");
  const [dest, setDest] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [requested, setRequested] = useState(false);
  const key = useRef(new IntentKey());
  const sig = useRef("");
  const busy = useRef(false);

  const request = useMutation({
    mutationFn: (v: { amount_minor: number; destination: string }) =>
      walletApi.requestPayout({ ...v, method: "upi" }, key.current.current()),
  });

  async function submit() {
    if (busy.current) return;
    setError(null);
    setRequested(false);
    const minor = parseAmountToMinor(amount);
    const destination = dest.trim();
    if (minor === null || minor < MIN_PAYOUT_MINOR) {
      setError(`Minimum payout is ${formatMoney(MIN_PAYOUT_MINOR, "INR")}`);
      return;
    }
    if (!destination) {
      setError("Enter where to send the payout");
      return;
    }
    busy.current = true;
    const s = `${minor}:${destination}`;
    if (sig.current !== s) key.current.reset();
    sig.current = s;
    try {
      await request.mutateAsync({ amount_minor: minor, destination });
      key.current.reset();
      sig.current = "";
      setAmount("");
      setRequested(true);
      invalidate();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      busy.current = false;
    }
  }

  if (summary.isError) {
    return (
      <Screen>
        <TestModeBanner />
        <QueryError message="Couldn't load your earnings." onRetry={() => summary.refetch()} />
      </Screen>
    );
  }
  const s = summary.data;
  if (!s) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }
  const money = (n: number) => formatMoney(n, s.currency);

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <TestModeBanner />
        <View style={styles.grid}>
          <StatCard label="Balance" value={money(s.balance_minor)} />
          <StatCard label="Lifetime" value={money(s.lifetime_minor)} />
        </View>
        <View style={styles.grid}>
          <StatCard label="Pending payout" value={money(s.pending_payout_minor)} />
          <StatCard label="Superlikes" value={String(s.superlike_count)} />
        </View>

        <Text variant="heading">Earnings by content</Text>
        {content.items.length === 0 ? (
          <Text color="textSecondary">No earnings yet</Text>
        ) : (
          content.items.map((c) => (
            <View key={`${c.content_type}:${c.content_id}`} style={styles.item}>
              <Text variant="bodyStrong" numberOfLines={1}>
                {c.title || "Untitled"}
              </Text>
              <Text variant="caption" color="textSecondary">
                {c.superlike_count} superlikes · {money(c.earned_minor)}
              </Text>
            </View>
          ))
        )}
        {content.hasNextPage ? <Button label="Load more content" variant="ghost" onPress={() => content.fetchNextPage()} /> : null}

        <Text variant="heading">Request a payout</Text>
        <Text variant="caption" color="textSecondary">
          Payouts are recorded as pending. Nothing is sent in test mode.
        </Text>
        <Input
          label="Amount (₹)"
          accessibilityLabel="Payout amount in rupees"
          keyboardType="decimal-pad"
          value={amount}
          onChangeText={setAmount}
        />
        <Input
          label="UPI ID"
          accessibilityLabel="UPI ID"
          value={dest}
          onChangeText={setDest}
          autoCapitalize="none"
          autoCorrect={false}
        />
        {error ? <Text color="danger">{error}</Text> : null}
        {requested ? <Text color="success">Payout requested — pending</Text> : null}
        <Button label="Request payout" loading={request.isPending} onPress={submit} />

        {payouts.items.length > 0 ? <Text variant="heading">Payout requests</Text> : null}
        {payouts.items.map((p) => (
          <View key={p.id} style={styles.item}>
            <Text variant="bodyStrong">{money(p.amount_minor)}</Text>
            <Text variant="caption" color="textSecondary">
              {p.destination} · {p.status}
            </Text>
          </View>
        ))}

        <Text variant="heading">History</Text>
        {history.items.length === 0 ? <Text color="textSecondary">No history yet</Text> : null}
        {history.items.map((t) => (
          <TransactionRow key={t.id} tx={t} />
        ))}
        {history.hasNextPage ? <Button label="Load more history" variant="ghost" onPress={() => history.fetchNextPage()} /> : null}
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  grid: { flexDirection: "row", gap: spacing.md },
  item: { gap: 2, paddingVertical: spacing.xs },
});
