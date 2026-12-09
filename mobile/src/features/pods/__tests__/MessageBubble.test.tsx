import { fireEvent, render, screen } from "@testing-library/react-native";

import { makeMessage, makePodUser } from "@/test/fixtures/pods";

import type { ChatMessage } from "../chat/messageList";
import { MessageBubble } from "../components/MessageBubble";

const base = (over: Partial<ChatMessage> = {}): ChatMessage => makeMessage({ body: "hello world", ...over });

const noop = () => undefined;
const handlers = { onLongPress: noop, onToggleReaction: noop, onRetry: noop, onDiscard: noop, onOpenReply: noop };

describe("<MessageBubble />", () => {
  it("shows_author_and_body", () => {
    render(<MessageBubble message={base()} reply={null} {...handlers} />);
    expect(screen.getByText("Bob")).toBeTruthy();
    expect(screen.getByText("hello world")).toBeTruthy();
  });

  it("falls_back_to_the_username_without_a_display_name", () => {
    render(<MessageBubble message={base({ author: makePodUser({ display_name: null, username: "zed" }) })} reply={null} {...handlers} />);
    expect(screen.getByText("zed")).toBeTruthy();
  });

  it("highlights_mentions_as_their_own_nodes", () => {
    render(<MessageBubble message={base({ body: "hi @ada, ping" })} reply={null} {...handlers} />);
    expect(screen.getByText("@ada")).toBeTruthy();
  });

  it("marks_edited_messages", () => {
    render(<MessageBubble message={base({ edited_at: "2026-12-10T10:05:00Z" })} reply={null} {...handlers} />);
    expect(screen.getByText("(edited)")).toBeTruthy();
  });

  it("renders_a_tombstone_for_deleted_messages_without_the_body_or_reactions", () => {
    render(
      <MessageBubble
        message={base({ body: "", deleted_at: "2026-12-10T11:00:00Z", reactions: [{ emoji: "👍", count: 1, me: false }] })}
        reply={null}
        {...handlers}
      />,
    );
    expect(screen.getByText("Message deleted")).toBeTruthy();
    expect(screen.queryByText(/👍/)).toBeNull();
  });

  it("renders_unicode_and_rtl_text_unchanged", () => {
    render(<MessageBubble message={base({ body: "مرحبا 👋 こんにちは" })} reply={null} {...handlers} />);
    expect(screen.getByText("مرحبا 👋 こんにちは")).toBeTruthy();
  });

  it("shows_a_reply_preview_and_opens_the_original", () => {
    const onOpenReply = jest.fn();
    render(
      <MessageBubble
        message={base({ reply_to_id: "m0" })}
        reply={{ id: "m0", author: makePodUser({ username: "ada", display_name: "Ada" }), body: "original text", deleted: false }}
        {...handlers}
        onOpenReply={onOpenReply}
      />,
    );
    expect(screen.getByText("Ada")).toBeTruthy();
    fireEvent.press(screen.getByText("original text"));
    expect(onOpenReply).toHaveBeenCalledWith("m0");
  });

  it("says_so_when_the_replied_to_message_was_deleted_or_is_unavailable", () => {
    const { rerender } = render(
      <MessageBubble message={base({ reply_to_id: "m0" })} reply={{ id: "m0", author: null, body: "", deleted: true }} {...handlers} />,
    );
    expect(screen.getByText("Original message was deleted")).toBeTruthy();
    rerender(<MessageBubble message={base({ reply_to_id: "m0" })} reply={{ id: "m0", author: null, body: "", deleted: false, unknown: true }} {...handlers} />);
    expect(screen.getByText("Original message unavailable")).toBeTruthy();
  });

  it("renders_reaction_chips_and_toggles_on_tap", () => {
    const onToggleReaction = jest.fn();
    render(
      <MessageBubble
        message={base({ reactions: [{ emoji: "🔥", count: 3, me: true }, { emoji: "👍", count: 1, me: false }] })}
        reply={null}
        {...handlers}
        onToggleReaction={onToggleReaction}
      />,
    );
    expect(screen.getByLabelText("🔥 3 reactions, you reacted").props.accessibilityState).toMatchObject({ selected: true });
    expect(screen.getByLabelText("👍 1 reaction").props.accessibilityState).toMatchObject({ selected: false });
    fireEvent.press(screen.getByText("🔥 3"));
    expect(onToggleReaction).toHaveBeenCalledWith("🔥");
  });

  it("long_press_opens_actions_with_the_message", () => {
    const onLongPress = jest.fn();
    const msg = base();
    render(<MessageBubble message={msg} reply={null} {...handlers} onLongPress={onLongPress} />);
    fireEvent(screen.getByText("hello world"), "longPress");
    expect(onLongPress).toHaveBeenCalledWith(msg);
  });

  it("a_pending_message_says_sending_and_has_no_actions", () => {
    const onLongPress = jest.fn();
    render(<MessageBubble message={base({ id: "local:n1", pending: true })} reply={null} {...handlers} onLongPress={onLongPress} />);
    expect(screen.getByText("Sending…")).toBeTruthy();
    fireEvent(screen.getByText("hello world"), "longPress");
    expect(onLongPress).not.toHaveBeenCalled();
  });

  it("a_failed_message_offers_retry_and_discard", () => {
    const onRetry = jest.fn();
    const onDiscard = jest.fn();
    render(
      <MessageBubble message={base({ id: "local:n1", client_nonce: "n1", failed: true })} reply={null} {...handlers} onRetry={onRetry} onDiscard={onDiscard} />,
    );
    expect(screen.getByText("Failed to send")).toBeTruthy();
    fireEvent.press(screen.getByText("Retry"));
    fireEvent.press(screen.getByText("Discard"));
    expect(onRetry).toHaveBeenCalledWith("n1");
    expect(onDiscard).toHaveBeenCalledWith("n1");
  });
});
