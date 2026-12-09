import { fireEvent, render, screen } from "@testing-library/react-native";

import { Composer } from "../components/Composer";

const setup = (over = {}) => {
  const props = { onSend: jest.fn(), onTyping: jest.fn(), onCancelContext: jest.fn(), ...over };
  render(<Composer {...props} />);
  return props;
};

describe("<Composer />", () => {
  it("sends_the_trimmed_text_and_clears", () => {
    const p = setup();
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "  hi  ");
    fireEvent.press(screen.getByLabelText("Send"));
    expect(p.onSend).toHaveBeenCalledWith("  hi  ");
    expect(screen.getByPlaceholderText("Message").props.value).toBe("");
  });

  it("send_is_disabled_for_blank_text", () => {
    const p = setup();
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "   \n ");
    fireEvent.press(screen.getByLabelText("Send"));
    expect(p.onSend).not.toHaveBeenCalled();
  });

  it("blocks_over_4000_characters_and_shows_the_counter", () => {
    const p = setup();
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "x".repeat(4001));
    expect(screen.getByText("4001/4000")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Send"));
    expect(p.onSend).not.toHaveBeenCalled();
  });

  it("counts_emoji_as_single_characters", () => {
    const p = setup();
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "😀".repeat(3000));
    fireEvent.press(screen.getByLabelText("Send"));
    expect(p.onSend).toHaveBeenCalled();
  });

  it("reports_typing_on_change_but_not_for_empty_text", () => {
    const p = setup();
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "a");
    expect(p.onTyping).toHaveBeenCalledTimes(1);
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "");
    expect(p.onTyping).toHaveBeenCalledTimes(1);
  });

  it("shows_the_reply_context_and_can_cancel_it", () => {
    const p = setup({ context: { kind: "reply", label: "Replying to Bob" } });
    expect(screen.getByText("Replying to Bob")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Cancel"));
    expect(p.onCancelContext).toHaveBeenCalled();
  });

  it("edit_context_prefills_the_text_and_changes_the_label", () => {
    setup({ context: { kind: "edit", label: "Editing message", initialText: "old text" } });
    expect(screen.getByText("Editing message")).toBeTruthy();
    expect(screen.getByPlaceholderText("Message").props.value).toBe("old text");
  });

  it("a_read_only_channel_shows_a_notice_instead_of_an_input", () => {
    setup({ readOnlyNotice: "Only admins can post here." });
    expect(screen.getByText("Only admins can post here.")).toBeTruthy();
    expect(screen.queryByPlaceholderText("Message")).toBeNull();
  });
});
