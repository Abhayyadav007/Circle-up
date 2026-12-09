import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext } from "react";
import { ActivityIndicator, Alert, FlatList, Pressable, StyleSheet, View } from "react-native";

import type { ApiError } from "@/api/client";
import { Button, Screen, Text } from "@/components/ui";
import type { RootStackParamList, RootStackScreenProps } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { ProductRow } from "../components/ProductRow";
import { useStore, useStoreMutations, useStoreProducts } from "../hooks/useStores";

/** Studio > Stores > one store: status controls and product management (owner view shows hidden products). */
export function StudioStoreScreen({ route }: RootStackScreenProps<"StudioStore">) {
  const { storeId } = route.params;
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const store = useStore(storeId);
  const products = useStoreProducts(storeId);
  const { update, archive, deleteProduct } = useStoreMutations();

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
  const paused = s.status === "paused";

  function confirmArchive() {
    Alert.alert("Archive this store?", "Its products stop being shown and its ad campaigns are archived with unspent credits refunded.", [
      { text: "Cancel", style: "cancel" },
      { text: "Archive", style: "destructive", onPress: () => archive.mutate(storeId, { onSuccess: () => nav?.goBack() }) },
    ]);
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={products.products}
        keyExtractor={(p) => p.id}
        contentContainerStyle={styles.list}
        ListHeaderComponent={
          <View style={styles.header}>
            <Text variant="title">{s.name}</Text>
            {s.description ? <Text color="textSecondary">{s.description}</Text> : null}
            <Text variant="caption" color="textSecondary">{`Status: ${s.status}`}</Text>
            <View style={styles.actions}>
              <Button
                label={paused ? "Resume store" : "Pause store"}
                accessibilityLabel={paused ? "Resume store" : "Pause store"}
                variant="secondary"
                fullWidth={false}
                loading={update.isPending}
                onPress={() => update.mutate({ id: storeId, input: { status: paused ? "active" : "paused" } })}
              />
              <Button label="Archive store" accessibilityLabel="Archive store" variant="outline" fullWidth={false} onPress={confirmArchive} />
            </View>
            <Button label="Add product" accessibilityLabel="Add product" onPress={() => nav?.navigate("StudioProduct", { storeId })} />
            <Text variant="heading">Products</Text>
          </View>
        }
        renderItem={({ item }) => (
          <ProductRow
            product={item}
            onPress={(p) => nav?.navigate("StudioProduct", { storeId, productId: p.id })}
            trailing={
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={`Delete ${item.title}`}
                hitSlop={8}
                onPress={() =>
                  Alert.alert("Delete product?", item.title, [
                    { text: "Cancel", style: "cancel" },
                    { text: "Delete", style: "destructive", onPress: () => deleteProduct.mutate(item.id) },
                  ])
                }
              >
                <Text color="danger" variant="caption">
                  Delete
                </Text>
              </Pressable>
            }
          />
        )}
        onEndReached={() => products.hasNextPage && products.fetchNextPage()}
        ListEmptyComponent={products.isLoading ? <ActivityIndicator color={colors.primary} /> : <Text color="textSecondary">No products yet</Text>}
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  list: { padding: spacing.lg },
  header: { gap: spacing.sm, marginBottom: spacing.md },
  actions: { flexDirection: "row", gap: spacing.sm },
});
