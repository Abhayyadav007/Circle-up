import { StyleSheet, View } from "react-native";

import { Button, Text } from "@/components/ui";
import { spacing } from "@/theme";

export function QueryError({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <View style={styles.box}>
      <Text color="danger">{message}</Text>
      <Button label="Retry" variant="outline" onPress={onRetry} />
    </View>
  );
}

const styles = StyleSheet.create({ box: { alignItems: "center", gap: spacing.md, marginTop: spacing.xxl } });
