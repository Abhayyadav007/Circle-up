import { useEffect, useMemo, useRef, useState } from "react";
import { ActivityIndicator, FlatList, KeyboardAvoidingView, Platform, StyleSheet, View } from "react-native";

import { Button, Screen, Text } from "@/components/ui";
import { useProfile } from "@/features/profile/hooks/useProfile";
import { QueryError } from "@/features/studio/components/QueryError";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import type { PodUser } from "../api/types";
import { resolveReply, type ChatMessage } from "../chat/messageList";
import { Composer, type ComposerContext } from "../components/Composer";
import { MessageActions } from "../components/MessageActions";
import { MessageBubble } from "../components/MessageBubble";
import { useChannelChat } from "../hooks/useChannelChat";
import { useChannels, usePod } from "../hooks/usePods";

export function ChatScreen(props: RootStackScreenProps<"PodChat">) {
  const profile = useProfile();
  if (profile.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }
  if (profile.isError || !profile.data) {
    return (
      <Screen>
        <QueryError message="Couldn't load your profile." onRetry={() => profile.refetch()} />
      </Screen>
    );
  }
  const p = profile.data;
  const me: PodUser = { id: p.id, username: p.username, display_name: p.display_name, avatar_url: p.avatar_url };
  return <Chat {...props} me={me} />;
}

function typingText(names: string[]): string | null {
  if (names.length === 0) return null;
  if (names.length === 1) return `${names[0]} is typing…`;
  if (names.length === 2) return `${names[0]} and ${names[1]} are typing…`;
  return "Several people are typing…";
}

function Chat({ route, navigation, me }: RootStackScreenProps<"PodChat"> & { me: PodUser }) {
  const { podId, channelId, channelName } = route.params;
  const chat = useChannelChat({ channelId, podId, me });
  const pod = usePod(podId);
  const channels = useChannels(podId);
  const listRef = useRef<FlatList<ChatMessage>>(null);

  const [selected, setSelected] = useState<ChatMessage | null>(null);
  const [replyTo, setReplyTo] = useState<ChatMessage | null>(null);
  const [editing, setEditing] = useState<ChatMessage | null>(null);

  useEffect(() => {
    navigation.setOptions({ title: `# ${channelName}` });
  }, [navigation, channelName]);

  // Newest first for the inverted list.
  const data = useMemo(() => [...chat.messages].reverse(), [chat.messages]);

  const role = pod.data?.my_role ?? null;
  const isAdmin = role === "admin" || role === "owner";
  const channel = channels.data?.find((c) => c.id === channelId);
  const ready = !!pod.data && !!channels.data;
  const readOnly = ready && channel?.kind === "announcement" && !isAdmin ? "Only admins can post in announcements." : null;

  const back = () => navigation.goBack();

  if (chat.forbidden || chat.removed) {
    return (
      <Screen style={styles.center}>
        <Text variant="heading">You no longer have access to this pod.</Text>
        <Button label="Back to pods" fullWidth={false} onPress={back} />
      </Screen>
    );
  }
  if (chat.channelGone) {
    return (
      <Screen style={styles.center}>
        <Text variant="heading">This channel was deleted.</Text>
        <Button label="Back to pods" fullWidth={false} onPress={back} />
      </Screen>
    );
  }
  if (chat.error && chat.messages.length === 0) {
    return (
      <Screen>
        <QueryError message="Couldn't load messages." onRetry={() => void chat.reload()} />
      </Screen>
    );
  }

  const context: ComposerContext | null = editing
    ? { kind: "edit", label: "Editing message", initialText: editing.body }
    : replyTo
      ? { kind: "reply", label: `Replying to ${replyTo.author.display_name ?? replyTo.author.username}` }
      : null;

  const onSend = (text: string) => {
    if (editing) {
      void chat.edit(editing.id, text);
      setEditing(null);
      return;
    }
    void chat.send(text, replyTo?.id);
    setReplyTo(null);
  };

  const canEdit = !!selected && selected.author.id === me.id && !selected.deleted_at;
  const canDelete = !!selected && !selected.deleted_at && (selected.author.id === me.id || isAdmin);

  const jumpTo = (id: string) => {
    const index = data.findIndex((m) => m.id === id);
    if (index >= 0) {
      try {
        listRef.current?.scrollToIndex({ index, viewPosition: 0.5, animated: true });
      } catch {
        // not rendered yet; ignore
      }
    }
  };

  const typing = typingText(chat.typing);
  const banner = chat.sendError?.message ?? chat.actionError?.message ?? null;

  return (
    <Screen padded={false} edges={["bottom"]}>
      <KeyboardAvoidingView style={styles.flex} behavior={Platform.OS === "ios" ? "padding" : undefined} keyboardVerticalOffset={90}>
        {chat.connection === "reconnecting" ? (
          <View style={styles.banner}><Text variant="caption" color="textInverse">Reconnecting…</Text></View>
        ) : null}

        {chat.loading ? (
          <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
        ) : (
          <FlatList
            ref={listRef}
            testID="chat-list"
            inverted
            data={data}
            keyExtractor={(m) => m.id}
            contentContainerStyle={styles.list}
            renderItem={({ item }) => (
              <MessageBubble
                message={item}
                reply={resolveReply(chat.messages, item)}
                onLongPress={setSelected}
                onToggleReaction={(e) => void chat.toggleReaction(item.id, e)}
                onRetry={(n) => void chat.retry(n)}
                onDiscard={chat.discard}
                onOpenReply={jumpTo}
              />
            )}
            onScrollToIndexFailed={() => undefined}
            onEndReachedThreshold={0.5}
            onEndReached={() => void chat.loadOlder()}
            ListFooterComponent={chat.loadingOlder ? <ActivityIndicator color={colors.primary} /> : null}
            ListEmptyComponent={<Text color="textSecondary" style={styles.empty}>No messages yet. Say hello!</Text>}
          />
        )}

        {typing ? <Text variant="caption" color="textSecondary" style={styles.pad}>{typing}</Text> : null}
        {banner ? <Text variant="caption" color="danger" style={styles.pad}>{banner}</Text> : null}
        <View style={styles.pad}>
          {ready || !channel ? (
            <Composer
              key={editing?.id ?? "compose"}
              onSend={onSend}
              onTyping={chat.notifyTyping}
              context={context}
              onCancelContext={() => {
                setEditing(null);
                setReplyTo(null);
              }}
              readOnlyNotice={readOnly}
            />
          ) : null}
        </View>
      </KeyboardAvoidingView>

      <MessageActions
        visible={selected != null}
        canEdit={canEdit}
        canDelete={canDelete}
        onClose={() => setSelected(null)}
        onReply={() => {
          setReplyTo(selected);
          setEditing(null);
          setSelected(null);
        }}
        onEdit={() => {
          setEditing(selected);
          setReplyTo(null);
          setSelected(null);
        }}
        onDelete={() => {
          if (selected) void chat.remove(selected.id);
          setSelected(null);
        }}
        onReact={(e) => {
          if (selected) void chat.toggleReaction(selected.id, e);
          setSelected(null);
        }}
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  flex: { flex: 1 },
  center: { alignItems: "center", justifyContent: "center", gap: spacing.md },
  list: { paddingHorizontal: spacing.lg },
  pad: { paddingHorizontal: spacing.lg },
  banner: { backgroundColor: colors.warning, padding: spacing.xs, alignItems: "center" },
  empty: { textAlign: "center", marginTop: spacing.xxl, transform: [{ scaleY: -1 }] },
});
