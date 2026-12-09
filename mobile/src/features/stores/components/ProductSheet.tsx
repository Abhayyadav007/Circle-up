import { useState } from "react";
import { Modal, Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Button, RemoteImage, Text } from "@/components/ui";
import { pickImageUrl } from "@/lib/imageUrl";
import { colors, radius, spacing } from "@/theme";

import type { Product } from "../api/types";
import { openExternal } from "../lib/openExternal";
import { formatMoney } from "../lib/rules";

export function ProductSheet({
  product,
  onClose,
  onViewStore,
  onOpenShop,
}: {
  product: Product | null;
  onClose: () => void;
  onViewStore: (storeId: string) => void;
  /** Called after a successful open; ad items use it to record a click. */
  onOpenShop?: (product: Product) => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const soldOut = product != null && product.stock === 0;

  async function visit() {
    if (!product || soldOut) return;
    setError(null);
    if (await openExternal(product.external_url)) onOpenShop?.(product);
    else setError("This link can't be opened.");
  }

  function close() {
    setError(null);
    onClose();
  }

  return (
    <Modal visible={product != null} transparent animationType="slide" onRequestClose={close}>
      <Pressable style={styles.backdrop} onPress={close} accessibilityLabel="Close product" />
      {product ? (
        <View style={styles.sheet}>
          <ScrollView contentContainerStyle={styles.content}>
            {product.images.length > 0 ? (
              <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.images}>
                {product.images.map((img) => (
                  <RemoteImage key={img.key} uri={pickImageUrl(img, "medium")} style={styles.image} />
                ))}
              </ScrollView>
            ) : null}
            <Text variant="title">{product.title}</Text>
            <Text variant="heading">{formatMoney(product.price_minor, product.currency)}</Text>
            {soldOut ? (
              <Text color="danger">Out of stock</Text>
            ) : product.stock != null ? (
              <Text variant="caption" color="textSecondary">{`${product.stock} in stock`}</Text>
            ) : null}
            {product.description ? <Text>{product.description}</Text> : null}
            <Pressable accessibilityRole="button" accessibilityLabel="View store" onPress={() => onViewStore(product.store.id)}>
              <Text variant="bodyStrong" color="primary">
                {product.store.name}
              </Text>
            </Pressable>
            {error ? (
              <Text variant="caption" color="danger">
                {error}
              </Text>
            ) : null}
            <Button label="Visit shop" accessibilityLabel="Visit shop" disabled={soldOut} onPress={visit} />
          </ScrollView>
        </View>
      ) : null}
    </Modal>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, backgroundColor: "#0008" },
  sheet: {
    maxHeight: "75%",
    backgroundColor: colors.surface,
    borderTopLeftRadius: radius.lg,
    borderTopRightRadius: radius.lg,
  },
  content: { padding: spacing.lg, gap: spacing.md },
  images: { gap: spacing.sm },
  image: { width: 220, height: 220, borderRadius: radius.md },
});
