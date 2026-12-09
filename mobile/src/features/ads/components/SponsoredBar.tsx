import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useEffect, useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { ProductSheet } from "@/features/stores/components/ProductSheet";
import type { RootStackParamList } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import { adsApi } from "../api/adsApi";
import type { Sponsored } from "../api/types";
import { ctaLabel } from "../lib/cta";

/** Serves already counted this session, so list re-mounts don't re-report an impression. */
const reported = new Set<string>();

/** Test hook: forget which serves were reported. */
export const resetReportedImpressions = () => reported.clear();

/**
 * "Sponsored" strip for a served ad: label, headline, CTA. Records one impression per serve
 * (fire-and-forget; failures never affect the card) and a click on CTA, then opens the product
 * sheet or the store page.
 */
export function SponsoredBar({ sponsored }: { sponsored: Sponsored }) {
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const [sheet, setSheet] = useState(false);
  const { serve_id: serveId } = sponsored;

  useEffect(() => {
    if (reported.has(serveId)) return;
    reported.add(serveId);
    adsApi.impression(serveId).catch(() => undefined);
  }, [serveId]);

  function onCta() {
    adsApi.click(serveId).catch(() => undefined);
    if (sponsored.product) setSheet(true);
    else if (sponsored.store) nav?.navigate("Store", { storeId: sponsored.store.id });
  }

  const label = ctaLabel(sponsored.cta);
  return (
    <View style={styles.bar}>
      <View style={styles.text}>
        <Text variant="caption" color="textSecondary">
          Sponsored
        </Text>
        <Text variant="bodyStrong" numberOfLines={2}>
          {sponsored.headline}
        </Text>
      </View>
      <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onCta} style={styles.cta}>
        <Text variant="caption" color="textInverse">
          {label}
        </Text>
      </Pressable>
      <ProductSheet
        product={sheet ? (sponsored.product ?? null) : null}
        onClose={() => setSheet(false)}
        onViewStore={(storeId) => {
          setSheet(false);
          nav?.navigate("Store", { storeId });
        }}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  bar: {
    flexDirection: "row",
    alignItems: "center",
    gap: spacing.md,
    padding: spacing.md,
    borderRadius: radius.md,
    backgroundColor: colors.surfaceAlt,
  },
  text: { flex: 1, gap: 2 },
  cta: { paddingHorizontal: spacing.md, paddingVertical: spacing.sm, borderRadius: radius.md, backgroundColor: colors.primary },
});
