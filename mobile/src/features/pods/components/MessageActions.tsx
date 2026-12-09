import { Modal, Pressable, StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

import { REACTION_EMOJIS } from "../api/types";

export type MessageActionsProps = {
  visible: boolean;
  canEdit: boolean;
  canDelete: boolean;
  onReply: () => void;
  onEdit: () => void;
  onDelete: () => void;
  onReact: (emoji: string) => void;
  onClose: () => void;
};

/** Bottom sheet opened by long-pressing a message. */
export function MessageActions({ visible, canEdit, canDelete, onReply, onEdit, onDelete, onReact, onClose }: MessageActionsProps) {
  return (
    <Modal visible={visible} transparent animationType="slide" onRequestClose={onClose}>
      <Pressable style={styles.backdrop} accessibilityLabel="Close actions" onPress={onClose}>
        <View style={styles.sheet}>
          <View style={styles.emojis}>
            {REACTION_EMOJIS.map((e) => (
              <Pressable key={e} accessibilityRole="button" accessibilityLabel={`React ${e}`} onPress={() => onReact(e)} style={styles.emoji}>
                <Text style={{ fontSize: 26 }}>{e}</Text>
              </Pressable>
            ))}
          </View>
          <Action label="Reply" onPress={onReply} />
          {canEdit ? <Action label="Edit" onPress={onEdit} /> : null}
          {canDelete ? <Action label="Delete" danger onPress={onDelete} /> : null}
        </View>
      </Pressable>
    </Modal>
  );
}

function Action({ label, onPress, danger }: { label: string; onPress: () => void; danger?: boolean }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress} style={styles.action}>
      <Text variant="bodyStrong" color={danger ? "danger" : "textPrimary"}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, justifyContent: "flex-end", backgroundColor: "rgba(0,0,0,0.4)" },
  sheet: { backgroundColor: colors.background, borderTopLeftRadius: radius.lg, borderTopRightRadius: radius.lg, padding: spacing.lg, gap: spacing.sm },
  emojis: { flexDirection: "row", flexWrap: "wrap", justifyContent: "space-between", marginBottom: spacing.sm },
  emoji: { padding: spacing.xs },
  action: { paddingVertical: spacing.md },
});
