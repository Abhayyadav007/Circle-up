import { Ionicons } from "@expo/vector-icons";
import { NavigationContext } from "@react-navigation/native";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useContext, useRef, useState } from "react";
import { Modal, Pressable, StyleSheet, View } from "react-native";

import { Button, Text } from "@/components/ui";
import { colors, palette, radius, spacing } from "@/theme";

import type { ContentType, SuperlikeResult, SuperlikeTier } from "../api/types";
import { walletApi } from "../api/walletApi";
import { useSuperlikeSummary, walletKeys } from "../hooks/useWallet";
import { apiError, errorMessage } from "../lib/errors";
import { IntentKey } from "../lib/idempotency";
import { formatMoney } from "../lib/money";
import { PLATFORM_FEE_PERCENT, SUPERLIKE_TIERS } from "../lib/superlike";

import { TestModeBanner } from "./TestModeBanner";

type Props = {
  contentType: ContentType;
  contentId: string;
  /** Light text for dark backgrounds (reels). */
  inverse?: boolean;
};

/** Superlike (TEST MODE): count badge + tier picker. Money only changes after the server confirms. */
export function SuperlikeButton({ contentType, contentId, inverse = false }: Props) {
  const nav = useContext(NavigationContext);
  const qc = useQueryClient();
  const summary = useSuperlikeSummary(contentType, contentId);
  const [open, setOpen] = useState(false);
  const [result, setResult] = useState<SuperlikeResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [insufficient, setInsufficient] = useState(false);
  const key = useRef(new IntentKey());
  const keyTier = useRef<SuperlikeTier | null>(null);
  const busy = useRef(false);

  const send = useMutation({
    mutationFn: (tier: SuperlikeTier) =>
      walletApi.superlike({ content_type: contentType, content_id: contentId, tier }, key.current.current()),
  });

  async function pick(tier: SuperlikeTier) {
    if (busy.current) return;
    busy.current = true;
    if (keyTier.current !== tier) key.current.reset();
    keyTier.current = tier;
    setError(null);
    setInsufficient(false);
    setResult(null);
    try {
      const r = await send.mutateAsync(tier);
      key.current.reset();
      keyTier.current = null;
      setResult(r);
      qc.invalidateQueries({ queryKey: walletKeys.superlike(contentType, contentId) });
      qc.invalidateQueries({ queryKey: ["wallet"] });
    } catch (e) {
      const err = apiError(e);
      if (err.status === 409 && err.code === "insufficient_funds") setInsufficient(true);
      else setError(errorMessage(e));
    } finally {
      busy.current = false;
    }
  }

  function close() {
    setOpen(false);
    setResult(null);
    setError(null);
    setInsufficient(false);
  }

  const tint = inverse ? colors.textInverse : colors.textPrimary;
  const count = summary.data?.count;

  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Superlike"
        onPress={() => setOpen(true)}
        style={styles.trigger}
      >
        <Ionicons name="flash-outline" size={inverse ? 30 : 22} color={tint} />
        {count != null ? (
          <Text variant={inverse ? "caption" : "bodyStrong"} color={inverse ? "textInverse" : "textPrimary"}>
            {count}
          </Text>
        ) : null}
      </Pressable>

      <Modal visible={open} transparent animationType="slide" onRequestClose={close}>
        <Pressable style={styles.backdrop} onPress={close} accessibilityLabel="Close superlike" />
        <View style={styles.sheet}>
          <Text variant="title">Send a superlike</Text>
          <TestModeBanner />
          <Text color="textSecondary">{100 - PLATFORM_FEE_PERCENT}% goes to the creator.</Text>

          {SUPERLIKE_TIERS.map((t) => (
            <Button
              key={t.tier}
              label={`${t.tier}x · ${formatMoney(t.amountMinor, "INR")}`}
              variant="secondary"
              loading={send.isPending && keyTier.current === t.tier}
              onPress={() => pick(t.tier)}
            />
          ))}

          {result ? (
            <View style={styles.feedback}>
              <Text color="success" variant="bodyStrong">
                Superlike sent
              </Text>
              <Text color="textSecondary">Balance {formatMoney(result.wallet_balance_minor, "INR")}</Text>
            </View>
          ) : null}
          {insufficient ? (
            <View style={styles.feedback}>
              <Text color="danger" variant="bodyStrong">
                Not enough balance
              </Text>
              <Button
                label="Top up"
                onPress={() => {
                  close();
                  nav?.navigate("TopUp" as never);
                }}
              />
            </View>
          ) : null}
          {error ? <Text color="danger">{error}</Text> : null}
        </View>
      </Modal>
    </>
  );
}

const styles = StyleSheet.create({
  trigger: { flexDirection: "row", alignItems: "center", gap: spacing.xs },
  backdrop: { flex: 1, backgroundColor: "rgba(0,0,0,0.4)" },
  sheet: {
    backgroundColor: palette.white,
    padding: spacing.lg,
    gap: spacing.md,
    borderTopLeftRadius: radius.lg,
    borderTopRightRadius: radius.lg,
  },
  feedback: { gap: spacing.sm },
});
