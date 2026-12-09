import { Modal, Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

import { MUTE_OPTIONS, type ModAction } from "../policy";

export function MemberActionsSheet({
  name,
  actions,
  onClose,
  onPromote,
  onDemote,
  onMute,
  onUnmute,
  onKick,
  onBan,
}: {
  name: string | null;
  actions: ModAction[];
  onClose: () => void;
  onPromote: () => void;
  onDemote: () => void;
  onMute: (minutes: number) => void;
  onUnmute: () => void;
  onKick: () => void;
  onBan: () => void;
}) {
  return (
    <Modal visible={name != null} transparent animationType="slide" onRequestClose={onClose}>
      <Pressable style={styles.backdrop} accessibilityLabel="Close member actions" onPress={onClose}>
        <View style={styles.sheet}>
          <Text variant="heading">{name}</Text>
          <ScrollView>
            {actions.includes("promote") ? <Row label="Make admin" onPress={onPromote} /> : null}
            {actions.includes("demote") ? <Row label="Remove admin" onPress={onDemote} /> : null}
            {actions.includes("mute") ? MUTE_OPTIONS.map((o) => <Row key={o.minutes} label={`Mute for ${o.label}`} onPress={() => onMute(o.minutes)} />) : null}
            {actions.includes("unmute") ? <Row label="Unmute" onPress={onUnmute} /> : null}
            {actions.includes("kick") ? <Row label="Kick" danger onPress={onKick} /> : null}
            {actions.includes("ban") ? <Row label="Ban" danger onPress={onBan} /> : null}
          </ScrollView>
        </View>
      </Pressable>
    </Modal>
  );
}

function Row({ label, onPress, danger }: { label: string; onPress: () => void; danger?: boolean }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress} style={styles.row}>
      <Text variant="bodyStrong" color={danger ? "danger" : "textPrimary"}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, justifyContent: "flex-end", backgroundColor: "rgba(0,0,0,0.4)" },
  sheet: { backgroundColor: colors.background, borderTopLeftRadius: radius.lg, borderTopRightRadius: radius.lg, padding: spacing.lg, maxHeight: "70%" },
  row: { paddingVertical: spacing.md },
});
