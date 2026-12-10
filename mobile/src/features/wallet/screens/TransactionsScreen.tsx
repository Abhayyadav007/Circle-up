import { ActivityIndicator, FlatList, StyleSheet } from "react-native";

import { Button, Screen, Text } from "@/components/ui";
import { QueryError } from "@/features/studio/components/QueryError";
import { colors, spacing } from "@/theme";

import { TransactionRow } from "../components/TransactionRow";
import { useTransactions } from "../hooks/useWallet";

export function TransactionsScreen() {
  const tx = useTransactions();
  return (
    <Screen padded={false}>
      <FlatList
        data={tx.items}
        keyExtractor={(t) => t.id}
        contentContainerStyle={styles.list}
        renderItem={({ item }) => <TransactionRow tx={item} />}
        ListEmptyComponent={
          tx.isError ? (
            <QueryError message="Couldn't load transactions." onRetry={() => tx.refetch()} />
          ) : tx.isLoading ? (
            <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xl }} />
          ) : (
            <Text color="textSecondary" style={styles.empty}>
              No transactions yet
            </Text>
          )
        }
        ListFooterComponent={
          tx.hasNextPage ? (
            <Button label="Load more" variant="ghost" loading={tx.isFetchingNextPage} onPress={() => tx.fetchNextPage()} />
          ) : null
        }
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { padding: spacing.lg },
  empty: { textAlign: "center", marginTop: spacing.xl },
});
