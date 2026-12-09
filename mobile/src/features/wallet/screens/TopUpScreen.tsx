import { useMutation } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { ActivityIndicator, ScrollView, StyleSheet, View } from "react-native";

import { Button, Card, Input, Screen, Text } from "@/components/ui";
import { FilterChips } from "@/features/studio/components/FilterChips";
import type { RootStackScreenProps } from "@/navigation/types";
import { spacing } from "@/theme";

import type { PayMethod, TopupIntent } from "../api/types";
import { walletApi } from "../api/walletApi";
import { TestModeBanner } from "../components/TestModeBanner";
import { useInvalidateWallet } from "../hooks/useWallet";
import { cryptoPayLink } from "../lib/deeplinks";
import { apiError, errorMessage } from "../lib/errors";
import { IntentKey } from "../lib/idempotency";
import { formatMoney, parseAmountToMinor } from "../lib/money";
import { openLink } from "../lib/openLink";

const MIN_MINOR = 100;
const MAX_MINOR = 1_000_000;
const METHODS = [
  { value: "upi" as const, label: "UPI" },
  { value: "evm" as const, label: "Ethereum" },
  { value: "solana" as const, label: "Solana" },
];

export function TopUpScreen({ route }: RootStackScreenProps<"TopUp">) {
  const [method, setMethod] = useState<PayMethod>(route.params?.method ?? "upi");
  const [amountText, setAmountText] = useState("");
  const [intent, setIntent] = useState<TopupIntent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [txHash, setTxHash] = useState("");
  const invalidate = useInvalidateWallet();

  // One idempotency key per (method, amount) intent; one per action on an existing intent.
  const createKey = useRef(new IntentKey());
  const createSig = useRef("");
  const actionKey = useRef(new IntentKey());
  const busy = useRef(false);

  const create = useMutation({
    mutationFn: (v: { amount_minor: number; method: PayMethod }) =>
      walletApi.createTopup(v, createKey.current.current()),
  });
  const confirm = useMutation({
    mutationFn: (id: string) => walletApi.mockConfirm(id, actionKey.current.current()),
  });
  const verify = useMutation({
    mutationFn: (v: { id: string; hash: string }) => walletApi.verifyTopup(v.id, v.hash, actionKey.current.current()),
  });

  async function guarded(fn: () => Promise<void>) {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    setNotice(null);
    try {
      await fn();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      busy.current = false;
    }
  }

  const onContinue = () =>
    guarded(async () => {
      const minor = parseAmountToMinor(amountText);
      if (minor === null || minor < MIN_MINOR || minor > MAX_MINOR) {
        setError(`Enter an amount between ${formatMoney(MIN_MINOR, "INR")} and ${formatMoney(MAX_MINOR, "INR")}`);
        return;
      }
      const sig = `${method}:${minor}`;
      if (createSig.current !== sig) createKey.current.reset();
      createSig.current = sig;
      const created = await create.mutateAsync({ amount_minor: minor, method });
      createKey.current.reset();
      createSig.current = "";
      actionKey.current.reset();
      setIntent(created);
    });

  const onOpenApp = () =>
    guarded(async () => {
      if (!intent) return;
      const url = intent.upi ? intent.upi.uri : intent.crypto ? cryptoPayLink(intent.crypto) : null;
      if (!url || !(await openLink(url))) {
        setNotice(
          intent.upi
            ? "No UPI app found. Pay manually using the details below."
            : "No wallet app found. Send the payment manually using the details below.",
        );
      }
    });

  const onSimulate = () =>
    guarded(async () => {
      if (!intent) return;
      try {
        const done = await confirm.mutateAsync(intent.id);
        setIntent(done);
        invalidate();
      } catch (e) {
        if (apiError(e).status === 404) setNotice("Test-mode confirmation is disabled on this server.");
        else throw e;
      }
    });

  const onVerify = () =>
    guarded(async () => {
      const hash = txHash.trim();
      if (!intent || !hash) return;
      const done = await verify.mutateAsync({ id: intent.id, hash });
      setIntent(done);
      invalidate();
    });

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <TestModeBanner />
        {!intent ? (
          <>
            <FilterChips<PayMethod> options={METHODS} selected={method} onSelect={(m) => m && setMethod(m)} />
            <Input
              label="Amount (₹)"
              accessibilityLabel="Amount in rupees"
              keyboardType="decimal-pad"
              value={amountText}
              onChangeText={setAmountText}
              placeholder="100"
            />
            <Button label="Continue" loading={create.isPending} onPress={onContinue} />
          </>
        ) : intent.status === "confirmed" ? (
          <Card>
            <Text variant="heading" color="success">
              Payment confirmed
            </Text>
            <Text color="textSecondary">{formatMoney(intent.amount_minor, intent.currency)} added to your wallet.</Text>
          </Card>
        ) : (
          <IntentDetails
            intent={intent}
            txHash={txHash}
            onTxHash={setTxHash}
            onOpenApp={onOpenApp}
            onSimulate={onSimulate}
            onVerify={onVerify}
            verifying={verify.isPending}
          />
        )}
        {create.isPending || confirm.isPending ? <ActivityIndicator /> : null}
        {notice ? <Text color="warning">{notice}</Text> : null}
        {error ? <Text color="danger">{error}</Text> : null}
      </ScrollView>
    </Screen>
  );
}

function IntentDetails(p: {
  intent: TopupIntent;
  txHash: string;
  onTxHash: (v: string) => void;
  onOpenApp: () => void;
  onSimulate: () => void;
  onVerify: () => void;
  verifying: boolean;
}) {
  const { intent } = p;
  return (
    <View style={styles.details}>
      <Card style={styles.card}>
        <Text variant="heading">Pay {formatMoney(intent.amount_minor, intent.currency)}</Text>
        {intent.upi ? (
          <>
            <Text color="textSecondary">Pay to</Text>
            <Text>{intent.upi.payee_vpa}</Text>
            <Text variant="caption" color="textSecondary">
              Reference {intent.upi.ref}
            </Text>
          </>
        ) : null}
        {intent.crypto ? (
          <>
            <Text color="textSecondary">
              Send {intent.crypto.amount_base_units} {intent.crypto.unit} to
            </Text>
            <Text selectable>{intent.crypto.to}</Text>
          </>
        ) : null}
      </Card>
      <Button label={intent.upi ? "Open UPI app" : "Open wallet app"} onPress={p.onOpenApp} />
      {intent.crypto ? (
        <>
          <Input
            label="Transaction hash"
            accessibilityLabel="Transaction hash"
            value={p.txHash}
            onChangeText={p.onTxHash}
            autoCapitalize="none"
            autoCorrect={false}
          />
          <Button label="Verify payment" variant="outline" loading={p.verifying} onPress={p.onVerify} />
        </>
      ) : null}
      <Button label="Simulate payment (test mode)" variant="ghost" onPress={p.onSimulate} />
    </View>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  details: { gap: spacing.md },
  card: { gap: spacing.xs },
});
