import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ActivityIndicator, Alert, Pressable, ScrollView, Share, StyleSheet, View } from "react-native";

import { Button, Card, Input, Screen, Text } from "@/components/ui";
import { FilterChips } from "@/features/studio/components/FilterChips";
import { QueryError } from "@/features/studio/components/QueryError";
import { colors, spacing } from "@/theme";

import type { Chain, LinkedWallet, LinkNonce } from "../api/types";
import { walletApi } from "../api/walletApi";
import { TestModeBanner } from "../components/TestModeBanner";
import { useLinks, useUnlink, walletKeys } from "../hooks/useWallet";
import { errorMessage } from "../lib/errors";

const MAX_LINKS = 5;
const CHAINS = [
  { value: "evm" as const, label: "EVM" },
  { value: "solana" as const, label: "Solana" },
];

export const shortAddress = (a: string) => (a.length > 12 ? `${a.slice(0, 6)}…${a.slice(-4)}` : a);
const chainName = (c: Chain) => (c === "evm" ? "Ethereum" : "Solana");

export function LinkedWalletsScreen() {
  const links = useLinks();
  const unlink = useUnlink();
  const qc = useQueryClient();
  const [chain, setChain] = useState<Chain>("evm");
  const [address, setAddress] = useState("");
  const [nonce, setNonce] = useState<LinkNonce | null>(null);
  const [signature, setSignature] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const [working, setWorking] = useState(false);

  const items = links.data ?? [];
  const atLimit = items.length >= MAX_LINKS;

  async function run(fn: () => Promise<void>) {
    if (working) return;
    setWorking(true);
    setError(null);
    setDone(false);
    try {
      await fn();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setWorking(false);
    }
  }

  const getNonce = () =>
    run(async () => {
      const addr = address.trim();
      if (!addr) {
        setError("Enter your wallet address");
        return;
      }
      setNonce(await walletApi.linkNonce(chain, addr));
    });

  const submit = () =>
    run(async () => {
      const sig = signature.trim();
      if (!sig) {
        setError("Paste the signature from your wallet app");
        return;
      }
      await walletApi.link({ chain, address: address.trim(), signature: sig });
      setNonce(null);
      setSignature("");
      setAddress("");
      setDone(true);
      await qc.invalidateQueries({ queryKey: walletKeys.links() });
    });

  function confirmUnlink(w: LinkedWallet) {
    Alert.alert("Unlink wallet?", shortAddress(w.address), [
      { text: "Cancel", style: "cancel" },
      { text: "Unlink", style: "destructive", onPress: () => unlink.mutate(w.id) },
    ]);
  }

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <TestModeBanner />
        {links.isError ? (
          <QueryError message="Couldn't load linked wallets." onRetry={() => links.refetch()} />
        ) : links.isLoading ? (
          <ActivityIndicator color={colors.primary} />
        ) : items.length === 0 ? (
          <Text color="textSecondary">No wallets linked</Text>
        ) : (
          items.map((w) => (
            <Card key={w.id} style={styles.row}>
              <View style={{ flex: 1 }}>
                <Text variant="bodyStrong">{chainName(w.chain)}</Text>
                <Text color="textSecondary">{shortAddress(w.address)}</Text>
              </View>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={`Unlink ${shortAddress(w.address)}`}
                onPress={() => confirmUnlink(w)}
              >
                <Text color="danger">Unlink</Text>
              </Pressable>
            </Card>
          ))
        )}

        {done ? <Text color="success">Wallet linked</Text> : null}

        {atLimit ? (
          <Text color="textSecondary">You&apos;ve reached the limit of {MAX_LINKS} linked wallets.</Text>
        ) : (
          <View style={styles.form}>
            <Text variant="heading">Link a wallet</Text>
            <FilterChips<Chain>
              options={CHAINS}
              selected={chain}
              onSelect={(c) => {
                if (c) {
                  setChain(c);
                  setNonce(null);
                }
              }}
            />
            <Input
              label="Address"
              accessibilityLabel="Wallet address"
              value={address}
              onChangeText={(v) => {
                setAddress(v);
                setNonce(null);
              }}
              autoCapitalize="none"
              autoCorrect={false}
            />
            {nonce ? (
              <>
                <Card>
                  <Text variant="caption" color="textSecondary">
                    Sign this message in your wallet app
                  </Text>
                  <Text selectable>{nonce.message}</Text>
                </Card>
                <Button
                  label="Share message"
                  variant="outline"
                  onPress={() => Share.share({ message: nonce.message }).catch(() => undefined)}
                />
                <Input
                  label="Signature"
                  accessibilityLabel="Signature"
                  value={signature}
                  onChangeText={setSignature}
                  autoCapitalize="none"
                  autoCorrect={false}
                />
                <Button label="Link wallet" loading={working} onPress={submit} />
              </>
            ) : (
              <Button label="Get message to sign" loading={working} onPress={getNonce} />
            )}
          </View>
        )}
        {error ? <Text color="danger">{error}</Text> : null}
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  row: { flexDirection: "row", alignItems: "center", gap: spacing.md },
  form: { gap: spacing.md },
});
