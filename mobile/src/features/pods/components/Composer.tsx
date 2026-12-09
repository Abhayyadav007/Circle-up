import { useEffect, useState } from "react";
import { Pressable, StyleSheet, TextInput, View } from "react-native";

import { Text } from "@/components/ui";
import { colors, radius, spacing, typography } from "@/theme";

import { MESSAGE_MAX_CHARS } from "../api/types";

export type ComposerContext =
  | { kind: "reply"; label: string }
  | { kind: "edit"; label: string; initialText: string };

export function Composer({
  onSend,
  onTyping,
  context,
  onCancelContext,
  readOnlyNotice,
}: {
  onSend: (text: string) => void;
  onTyping?: () => void;
  context?: ComposerContext | null;
  onCancelContext?: () => void;
  readOnlyNotice?: string | null;
}) {
  const [text, setText] = useState("");

  useEffect(() => {
    if (context?.kind === "edit") setText(context.initialText);
  }, [context]);

  if (readOnlyNotice) {
    return (
      <View style={styles.notice}>
        <Text color="textSecondary">{readOnlyNotice}</Text>
      </View>
    );
  }

  const length = Array.from(text).length;
  const tooLong = length > MESSAGE_MAX_CHARS;
  const canSend = text.trim().length > 0 && !tooLong;

  return (
    <View style={styles.wrap}>
      {context ? (
        <View style={styles.context}>
          <Text variant="caption" color="textSecondary" style={{ flex: 1 }}>{context.label}</Text>
          <Pressable accessibilityRole="button" accessibilityLabel="Cancel" onPress={() => { setText(""); onCancelContext?.(); }}>
            <Text variant="caption" color="textLink">Cancel</Text>
          </Pressable>
        </View>
      ) : null}
      <View style={styles.row}>
        <TextInput
          placeholder="Message"
          placeholderTextColor={colors.textSecondary}
          value={text}
          multiline
          onChangeText={(t) => {
            setText(t);
            if (t.length > 0) onTyping?.();
          }}
          style={[styles.input, typography.body, { color: colors.textPrimary }]}
        />
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Send"
          accessibilityState={{ disabled: !canSend }}
          disabled={!canSend}
          onPress={() => {
            onSend(text);
            setText("");
          }}
          style={[styles.send, !canSend && { opacity: 0.4 }]}
        >
          <Text variant="bodyStrong" color="textInverse">Send</Text>
        </Pressable>
      </View>
      {length > MESSAGE_MAX_CHARS - 200 ? (
        <Text variant="caption" color={tooLong ? "danger" : "textSecondary"}>{`${length}/${MESSAGE_MAX_CHARS}`}</Text>
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  wrap: { gap: spacing.xs, paddingVertical: spacing.sm },
  context: { flexDirection: "row", alignItems: "center", gap: spacing.sm, backgroundColor: colors.surfaceAlt, padding: spacing.sm, borderRadius: radius.md },
  row: { flexDirection: "row", alignItems: "flex-end", gap: spacing.sm },
  input: { flex: 1, maxHeight: 120, borderWidth: 1, borderColor: colors.border, borderRadius: radius.md, paddingHorizontal: spacing.md, paddingVertical: spacing.sm },
  send: { backgroundColor: colors.primary, borderRadius: radius.md, paddingHorizontal: spacing.lg, paddingVertical: spacing.sm },
  notice: { padding: spacing.md, alignItems: "center", backgroundColor: colors.surfaceAlt, borderRadius: radius.md },
});
