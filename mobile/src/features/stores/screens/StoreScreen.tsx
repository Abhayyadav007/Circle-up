import { useState } from "react";
import { ActivityIndicator, FlatList, StyleSheet, View } from "react-native";

import type { ApiError } from "@/api/client";
import { Button, RemoteImage, Screen, Text } from "@/components/ui";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import type { Product } from "../api/types";
import { ProductRow } from "../components/ProductRow";
import { ProductSheet } from "../components/ProductSheet";
import { useStore, useStoreProducts } from "../hooks/useStores";

/** Public store page: details + active products; tapping a product opens the sheet. */
export function StoreScreen({ route }: RootStackScreenProps<"Store">) {
  const { storeId } = route.params;
  const store = useStore(storeId);
  const products = useStoreProducts(storeId);
  const [open, setOpen] = useState<Product | null>(null);

  if (store.isLoading) {
    return (
      <Screen style={styles.center}>
        <ActivityIndicator color={colors.primary} />
      </Screen>
    );
  }
  if (store.isError || !store.data) {
    const notFound = (store.error as unknown as ApiError | null)?.status === 404;
    return (
      <Screen style={styles.center}>
        <Text variant="heading">{notFound ? "Store not found" : "Couldn't load this store."}</Text>
        {notFound ? null : <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => store.refetch()} />}
      </Screen>
    );
  }

  const s = store.data;
  return (
    <Screen padded={false}>
      <FlatList
        data={products.products}
        keyExtractor={(p) => p.id}
        contentContainerStyle={styles.list}
        ListHeaderComponent={
          <View style={styles.header}>
            <RemoteImage compact uri={s.logo_url} style={styles.logo} />
            <Text variant="title">{s.name}</Text>
            {s.description ? <Text color="textSecondary">{s.description}</Text> : null}
            <Text variant="heading">Products</Text>
          </View>
        }
        renderItem={({ item }) => <ProductRow product={item} onPress={setOpen} />}
        onEndReached={() => products.hasNextPage && products.fetchNextPage()}
        ListEmptyComponent={
          products.isLoading ? (
            <ActivityIndicator color={colors.primary} />
          ) : (
            <Text color="textSecondary">No products yet</Text>
          )
        }
      />
      <ProductSheet product={open} onClose={() => setOpen(null)} onViewStore={() => setOpen(null)} />
    </Screen>
  );
}

const styles = StyleSheet.create({
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  list: { padding: spacing.lg },
  header: { gap: spacing.sm, marginBottom: spacing.md },
  logo: { width: 72, height: 72, borderRadius: radius.lg },
});
