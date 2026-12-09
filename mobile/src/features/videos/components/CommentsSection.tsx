import { useState } from "react";
import { ActivityIndicator, Pressable, StyleSheet, View } from "react-native";

import type { CommentView } from "@/api/types";
import { Button, Text } from "@/components/ui";
import { CommentComposer } from "@/features/comments/components/CommentComposer";
import { CommentItem } from "@/features/comments/components/CommentItem";
import { colors, spacing } from "@/theme";

import { useCommentReplies, useVideoComments } from "../hooks/useVideoComments";

type ReplyTarget = { threadId: string; username: string };

/** Comments with one level of replies. Replying to a reply posts to its top-level thread. */
export function CommentsSection({ videoId }: { videoId: string }) {
  const c = useVideoComments(videoId);
  const [replyTo, setReplyTo] = useState<ReplyTarget | null>(null);

  if (c.isLoading) return <ActivityIndicator color={colors.primary} />;

  if (c.isError) {
    return (
      <View style={styles.center}>
        <Text color="textSecondary">Couldn't load comments.</Text>
        <Button label="Retry" variant="secondary" fullWidth={false} onPress={() => c.refetch()} />
      </View>
    );
  }

  const submit = (body: string) => {
    if (replyTo) {
      c.reply.mutate({ commentId: replyTo.threadId, body });
      setReplyTo(null);
    } else {
      c.add.mutate(body);
    }
  };

  return (
    <View style={styles.section}>
      <Text variant="heading">Comments</Text>
      {/* key remounts the composer when the target changes, so placeholder and text reset */}
      <CommentComposer
        key={replyTo?.threadId ?? "top"}
        placeholder={replyTo ? `Reply to ${replyTo.username}…` : undefined}
        onSubmit={submit}
        pending={c.add.isPending || c.reply.isPending}
      />
      {replyTo ? (
        <Pressable onPress={() => setReplyTo(null)}>
          <Text variant="caption" color="textSecondary">
            Cancel reply
          </Text>
        </Pressable>
      ) : null}

      {c.comments.length === 0 ? (
        <Text color="textSecondary">No comments yet. Start the conversation.</Text>
      ) : (
        c.comments.map((comment) => (
          <Thread
            key={comment.id}
            comment={comment}
            onReply={(username) => setReplyTo({ threadId: comment.id, username })}
            onDelete={(id) => c.remove.mutate(id)}
          />
        ))
      )}
      {c.hasNextPage ? (
        <Button label="More comments" variant="secondary" onPress={() => c.fetchNextPage()} />
      ) : null}
    </View>
  );
}

function Thread({
  comment,
  onReply,
  onDelete,
}: {
  comment: CommentView;
  onReply: (username: string) => void;
  onDelete: (id: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const count = comment.reply_count ?? 0;
  const { replies, isLoading } = useCommentReplies(comment.id, open);

  return (
    <View>
      <CommentRow comment={comment} onReply={onReply} onDelete={onDelete} />
      {count > 0 ? (
        <Pressable onPress={() => setOpen((v) => !v)} style={styles.indent}>
          <Text variant="caption" color="textLink">
            {open ? "Hide replies" : `View ${count} ${count === 1 ? "reply" : "replies"}`}
          </Text>
        </Pressable>
      ) : null}
      {open ? (
        <View style={styles.indent}>
          {isLoading ? <ActivityIndicator color={colors.primary} /> : null}
          {replies.map((r) => (
            <CommentRow key={r.id} comment={r} onReply={onReply} onDelete={onDelete} />
          ))}
        </View>
      ) : null}
    </View>
  );
}

function CommentRow({
  comment,
  onReply,
  onDelete,
}: {
  comment: CommentView;
  onReply: (username: string) => void;
  onDelete: (id: string) => void;
}) {
  return (
    <View>
      <CommentItem comment={comment} onDelete={onDelete} />
      <Pressable
        accessibilityLabel={`Reply to ${comment.author.username}`}
        onPress={() => onReply(comment.author.username)}
        style={styles.replyButton}
      >
        <Text variant="caption" color="textSecondary">
          Reply
        </Text>
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  section: { gap: spacing.md },
  center: { alignItems: "center", gap: spacing.sm },
  indent: { marginLeft: spacing.xl },
  replyButton: { marginLeft: 40, marginTop: -spacing.xs, paddingBottom: spacing.xs },
});
