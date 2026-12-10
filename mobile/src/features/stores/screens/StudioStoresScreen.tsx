import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useState } from "react";
import { ActivityIndicator, FlatList, Pressable, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { QueryError } from "@/features/studio/components/QueryError";
import { colors, spacing } from "@/theme";

import { useMyStores, useStoreMutations } from "../hooks/useStores";
import { validateStoreForm } from "../lib/rules";

function messageOf(err: unknown) {
  return err && typeof err === "object" && "message" in err ? String((err as { message: unknown }).message) : "Something went wrong.";
}

/** Studio > Stores: my stores plus a create form. */
export function StudioStoresScreen() {
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const stores = useMyStores();
  const { create } = useStoreMutations();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [serverError, setServerError] = useState<string | null>(null);

  function submit() {
    setServerError(null);
    const v = validateStoreForm({ name, description });
    if (!v.ok) return setErrors(v.errors);
    setErrors({});
    create.mutate(v.value, {
      onSuccess: (store) => {
        setName("");
        setDescription("");
        nav?.navigate("StudioStore", { storeId: store.id });
      },
      onError: (e) => setServerError(messageOf(e)),
    });
  }

  return (
    <Screen padded={false}>
      <FlatList
        data={stores.stores}
        keyExtractor={(s) => s.id}
        contentContainerStyle={styles.list}
        ListHeaderComponent={
          <View style={styles.form}>
            <Text variant="heading">New store</Text>
            <Input label="Name" accessibilityLabel="Store name" value={name} onChangeText={setName} error={errors.name} maxLength={200} />
            <Input
              label="Description"
              accessibilityLabel="Store description"
              multiline
              value={description}
              onChangeText={setDescription}
              error={errors.description}
            />
            {serverError ? (
              <Text variant="caption" color="danger">
                {serverError}
              </Text>
            ) : null}
            <Button label="Create store" accessibilityLabel="Create store" loading={create.isPending} onPress={submit} />
            <Text variant="heading" style={styles.yours}>
              Your stores
            </Text>
          </View>
        }
        renderItem={({ item }) => (
          <Pressable accessibilityRole="button" style={styles.row} onPress={() => nav?.navigate("StudioStore", { storeId: item.id })}>
            <Text variant="bodyStrong">{item.name}</Text>
            <Text variant="caption" color="textSecondary">
              {`${item.status} · ${item.product_count} ${item.product_count === 1 ? "product" : "products"}`}
            </Text>
          </Pressable>
        )}
        onEndReached={() => stores.hasNextPage && stores.fetchNextPage()}
        ListEmptyComponent={
          stores.isError ? (
            <QueryError message="Couldn't load your stores." onRetry={() => stores.refetch()} />
          ) : stores.isLoading ? (
            <ActivityIndicator color={colors.primary} />
          ) : (
            <Text color="textSecondary">You don&apos;t have a store yet.</Text>
          )
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  form: { gap: spacing.md, marginBottom: spacing.md },
  yours: { marginTop: spacing.md },
  row: { paddingVertical: spacing.md, borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: colors.border },
});
