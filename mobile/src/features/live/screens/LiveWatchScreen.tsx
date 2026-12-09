import { useIsFocused } from "@react-navigation/native";
import { useState } from "react";
import { ActivityIndicator, FlatList, KeyboardAvoidingView, Platform, Pressable, StyleSheet, View } from "react-native";

import type { ApiError } from "@/api/client";
import { Button, Input, Screen, Text } from "@/components/ui";
import { VideoPlayer } from "@/features/videos/components/VideoPlayer";
import { formatCount } from "@/features/videos/format";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import type { LiveStreamDto } from "../api/types";
import { CHAT_MAX_LEN, useLiveChat } from "../hooks/useLiveChat";
import { useLiveStream } from "../hooks/useLive";
import { useViewerHeartbeat } from "../hooks/useViewerHeartbeat";

export function LiveWatchScreen({ route, navigation }: RootStackScreenProps<"LiveWatch">) {
  const { streamId } = route.params;
  const q = useLiveStream(streamId);

  if (q.isLoading) {
    return (
      <Screen style={styles.center}>
        <ActivityIndicator color={colors.primary} />
      </Screen>
    );
  }

  if (q.isError || !q.data) {
    const notFound = (q.error as unknown as ApiError | null)?.status === 404;
    return (
      <Screen style={styles.center}>
        <Text variant="heading">{notFound ? "Stream not found" : "Couldn't load this stream."}</Text>
        {notFound ? null : <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => q.refetch()} />}
      </Screen>
    );
  }

  if (q.data.status === "ended") {
    const videoId = q.data.video_id;
    return (
      <Screen style={styles.center}>
        <Text variant="heading">This stream has ended</Text>
        <Text color="textSecondary">{q.data.title}</Text>
        {videoId ? (
          <Button label="Watch the recording" fullWidth={false} onPress={() => navigation.navigate("Watch", { videoId })} />
        ) : null}
      </Screen>
    );
  }

  return <LiveRoom stream={q.data} />;
}

function LiveRoom({ stream }: { stream: LiveStreamDto }) {
  const focused = useIsFocused();
  const viewers = useViewerHeartbeat(stream.id, focused);
  const chat = useLiveChat(stream.id, { enabled: focused });
  const [draft, setDraft] = useState("");
  const [sendFailed, setSendFailed] = useState(false);

  async function send() {
    const ok = await chat.send(draft);
    setSendFailed(!ok && draft.trim().length > 0);
    if (ok) setDraft("");
  }

  return (
    <Screen padded={false} edges={["bottom"]}>
      <KeyboardAvoidingView style={styles.fill} behavior={Platform.OS === "ios" ? "padding" : undefined}>
        <VideoPlayer hlsUrl={stream.hls_url} autoplay />
        <View style={styles.info}>
          <View style={styles.titleRow}>
            <View style={styles.badge}>
              <Text variant="caption" color="textInverse" style={styles.badgeText}>
                LIVE
              </Text>
            </View>
            <Text variant="caption" color="textSecondary">
              {formatCount(viewers ?? stream.viewer_count)} watching
            </Text>
          </View>
          <Text variant="title">{stream.title}</Text>
          <Text variant="caption" color="textSecondary">
            {stream.author.display_name ?? stream.author.username}
          </Text>
        </View>

        {chat.failing ? (
          <Text variant="caption" color="danger" style={styles.banner}>
            Chat is reconnecting…
          </Text>
        ) : null}

        <FlatList
          style={styles.fill}
          contentContainerStyle={styles.chat}
          data={chat.messages}
          keyExtractor={(m) => m.id}
          renderItem={({ item }) => (
            <View style={styles.message}>
              <Text style={styles.fill}>
                <Text variant="bodyStrong">{item.author.username} </Text>
                {item.body}
              </Text>
              {item.can_delete ? (
                <Pressable accessibilityRole="button" accessibilityLabel="Delete message" onPress={() => void chat.remove(item.id)}>
                  <Text color="textSecondary">✕</Text>
                </Pressable>
              ) : null}
            </View>
          )}
          ListEmptyComponent={<Text color="textSecondary">No messages yet — say hi!</Text>}
        />

        {sendFailed ? (
          <Text variant="caption" color="danger" style={styles.banner}>
            Couldn&apos;t send — try again.
          </Text>
        ) : null}
        <View style={styles.composer}>
          <View style={styles.fill}>
            <Input placeholder="Say something…" value={draft} onChangeText={setDraft} maxLength={CHAT_MAX_LEN} />
          </View>
          <Button label="Send" fullWidth={false} disabled={draft.trim().length === 0} onPress={send} />
        </View>
      </KeyboardAvoidingView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  center: { alignItems: "center", justifyContent: "center", gap: spacing.sm },
  info: { padding: spacing.lg, gap: spacing.xs },
  titleRow: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
  badge: { backgroundColor: colors.danger, borderRadius: radius.sm, paddingHorizontal: spacing.xs },
  badgeText: { fontWeight: "700" },
  chat: { paddingHorizontal: spacing.lg, gap: spacing.xs },
  message: { flexDirection: "row", gap: spacing.sm },
  banner: { paddingHorizontal: spacing.lg },
  composer: {
    flexDirection: "row",
    gap: spacing.sm,
    alignItems: "flex-start",
    padding: spacing.md,
    borderTopWidth: StyleSheet.hairlineWidth,
    borderTopColor: colors.border,
  },
});
