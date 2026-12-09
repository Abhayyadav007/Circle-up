import { Pressable, StyleSheet, View } from "react-native";

import { Avatar, Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

import type { ChatMessage, ResolvedReply } from "../chat/messageList";
import { tokenizeMentions } from "../chat/mentions";

type Props = {
  message: ChatMessage;
  reply: ResolvedReply | null;
  onLongPress: (m: ChatMessage) => void;
  onToggleReaction: (emoji: string) => void;
  onRetry: (nonce: string) => void;
  onDiscard: (nonce: string) => void;
  onOpenReply: (messageId: string) => void;
};

const name = (u: { display_name: string | null; username: string }) => u.display_name ?? u.username;

export function MessageBubble({ message: m, reply, onLongPress, onToggleReaction, onRetry, onDiscard, onOpenReply }: Props) {
  const deleted = !!m.deleted_at;
  const nonce = m.client_nonce ?? "";

  return (
    <View style={styles.row}>
      <Avatar uri={m.author.avatar_url} name={m.author.username} size={36} />
      <View style={styles.main}>
        <Text variant="bodyStrong">{name(m.author)}</Text>

        {reply ? (
          <Pressable onPress={() => onOpenReply(reply.id)} style={styles.reply}>
            {reply.unknown ? (
              <Text variant="caption" color="textSecondary">Original message unavailable</Text>
            ) : reply.deleted ? (
              <Text variant="caption" color="textSecondary">Original message was deleted</Text>
            ) : (
              <>
                <Text variant="caption" color="textSecondary">{reply.author ? name(reply.author) : ""}</Text>
                <Text variant="caption" numberOfLines={1}>{reply.body}</Text>
              </>
            )}
          </Pressable>
        ) : null}

        {deleted ? (
          <Text color="textSecondary" style={styles.italic}>Message deleted</Text>
        ) : (
          <Text
            onLongPress={m.pending || m.failed ? undefined : () => onLongPress(m)}
            style={m.failed ? { color: colors.danger } : undefined}
          >
            {tokenizeMentions(m.body).map((t, i) =>
              t.type === "mention" ? (
                <Text key={i} color="textLink" style={styles.mention}>{t.text}</Text>
              ) : (
                t.text
              ),
            )}
            {m.edited_at ? <Text variant="caption" color="textSecondary">{" "}(edited)</Text> : null}
          </Text>
        )}

        {!deleted && m.reactions.length > 0 ? (
          <View style={styles.reactions}>
            {m.reactions.map((r) => (
              <Pressable
                key={r.emoji}
                accessibilityRole="button"
                accessibilityLabel={`${r.emoji} ${r.count} ${r.count === 1 ? "reaction" : "reactions"}${r.me ? ", you reacted" : ""}`}
                accessibilityState={{ selected: r.me }}
                onPress={() => onToggleReaction(r.emoji)}
                style={[styles.chip, r.me && styles.chipOn]}
              >
                <Text variant="caption">{`${r.emoji} ${r.count}`}</Text>
              </Pressable>
            ))}
          </View>
        ) : null}

        {m.pending ? <Text variant="caption" color="textSecondary">Sending…</Text> : null}
        {m.failed ? (
          <View style={styles.failed}>
            <Text variant="caption" color="danger">Failed to send</Text>
            <Pressable onPress={() => onRetry(nonce)}><Text variant="caption" color="textLink">Retry</Text></Pressable>
            <Pressable onPress={() => onDiscard(nonce)}><Text variant="caption" color="textSecondary">Discard</Text></Pressable>
          </View>
        ) : null}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: spacing.sm, paddingVertical: spacing.sm },
  main: { flex: 1, gap: 2 },
  italic: { fontStyle: "italic" },
  mention: { fontWeight: "600" },
  reply: { borderLeftWidth: 2, borderLeftColor: colors.border, paddingLeft: spacing.sm },
  reactions: { flexDirection: "row", flexWrap: "wrap", gap: spacing.xs, marginTop: spacing.xs },
  chip: { paddingHorizontal: spacing.sm, paddingVertical: 2, borderRadius: radius.pill, backgroundColor: colors.surfaceAlt, borderWidth: 1, borderColor: colors.border },
  chipOn: { backgroundColor: colors.primaryLight, borderColor: colors.primary },
  failed: { flexDirection: "row", gap: spacing.md },
});
