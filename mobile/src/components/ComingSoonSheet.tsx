import { Modal, Pressable, StyleSheet, View } from "react-native";

import { Button, Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

type Props = { visible: boolean; onClose: () => void; title?: string };

/** Bottom sheet telling the user a feature is not available yet. */
export function ComingSoonSheet({ visible, onClose, title = "Wallet" }: Props) {
  return (
    <Modal visible={visible} transparent animationType="slide" onRequestClose={onClose}>
      <Pressable style={styles.backdrop} onPress={onClose} accessibilityLabel="Close" />
      <View style={styles.sheet}>
        <Text variant="title">{title}</Text>
        <Text color="textSecondary">Coming soon</Text>
        <Button label="Got it" onPress={onClose} />
      </View>
    </Modal>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, backgroundColor: "rgba(0,0,0,0.4)" },
  sheet: {
    backgroundColor: colors.background,
    padding: spacing.lg,
    gap: spacing.md,
    borderTopLeftRadius: radius.lg,
    borderTopRightRadius: radius.lg,
  },
});
