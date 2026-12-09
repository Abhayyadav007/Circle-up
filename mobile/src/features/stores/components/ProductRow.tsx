import { Pressable, StyleSheet, View } from "react-native";

import { RemoteImage, Text } from "@/components/ui";
import { pickImageUrl } from "@/lib/imageUrl";
import { colors, radius, spacing } from "@/theme";

import type { Product } from "../api/types";
import { formatMoney } from "../lib/rules";

export function ProductRow({
  product,
  onPress,
  trailing,
}: {
  product: Product;
  onPress: (p: Product) => void;
  trailing?: React.ReactNode;
}) {
  const first = product.images[0];
  return (
    <Pressable accessibilityRole="button" onPress={() => onPress(product)} style={styles.row}>
      <RemoteImage compact uri={first ? pickImageUrl(first, "thumb") : null} style={styles.thumb} />
      <View style={styles.body}>
        <Text variant="bodyStrong" numberOfLines={2}>
          {product.title}
        </Text>
        <Text variant="caption" color="textSecondary">
          {formatMoney(product.price_minor, product.currency)}
        </Text>
        {!product.active ? (
          <Text variant="caption" color="danger">
            Hidden
          </Text>
        ) : product.stock === 0 ? (
          <Text variant="caption" color="danger">
            Out of stock
          </Text>
        ) : null}
      </View>
      {trailing}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: spacing.md, paddingVertical: spacing.sm, alignItems: "center" },
  thumb: { width: 64, height: 64, borderRadius: radius.md, backgroundColor: colors.surfaceAlt },
  body: { flex: 1, gap: 2 },
});
