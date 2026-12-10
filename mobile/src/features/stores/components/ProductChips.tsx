import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useState } from "react";
import { Pressable, ScrollView, StyleSheet } from "react-native";

import { Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import type { Product, TagTarget } from "../api/types";
import { useTags } from "../hooks/useStores";
import { formatMoney, formatTimecode } from "../lib/rules";
import { ProductSheet } from "./ProductSheet";

/**
 * Chips for the products tagged on a video/reel (`videos`) or post (`posts`).
 * Self-contained: renders nothing while loading, on error, or when untagged.
 */
export function ProductChips({ target, id, light }: { target: TagTarget; id: string; light?: boolean }) {
  // Context (not useNavigation) so chips also render outside a navigator, e.g. in isolated tests.
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const { tags } = useTags(target, id);
  const [open, setOpen] = useState<Product | null>(null);

  if (tags.length === 0) return null;

  return (
    <>
      <ScrollView
        horizontal
        showsHorizontalScrollIndicator={false}
        accessibilityLabel="Tagged products"
        contentContainerStyle={styles.row}
      >
        {tags.map((t) => (
          <Pressable
            key={t.product.id}
            accessibilityRole="button"
            onPress={() => setOpen(t.product)}
            style={[styles.chip, light && styles.chipLight]}
          >
            <Text variant="caption" style={{ color: light ? colors.textPrimary : colors.primaryDark }} numberOfLines={1}>
              {`${t.product.title} · ${formatMoney(t.product.price_minor, t.product.currency)}`}
            </Text>
            {t.timecode_ms != null ? (
              <Text variant="caption" color="textSecondary">
                {formatTimecode(t.timecode_ms)}
              </Text>
            ) : null}
          </Pressable>
        ))}
      </ScrollView>
      <ProductSheet
        product={open}
        onClose={() => setOpen(null)}
        onViewStore={(storeId) => {
          setOpen(null);
          nav?.navigate("Store", { storeId });
        }}
      />
    </>
  );
}

const styles = StyleSheet.create({
  row: { gap: spacing.sm, paddingVertical: spacing.xs },
  chip: {
    flexDirection: "row",
    alignItems: "center",
    gap: spacing.xs,
    maxWidth: 260,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.xs,
    borderRadius: radius.lg,
    backgroundColor: colors.primaryLight,
  },
  chipLight: { backgroundColor: "#fffd" },
});
