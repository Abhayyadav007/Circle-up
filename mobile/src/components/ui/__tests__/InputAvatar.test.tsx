import { fireEvent, render, screen } from "@testing-library/react-native";

import { Avatar, Input } from "@/components/ui";

describe("<Input />", () => {
  it("renders_label_and_error_and_forwards_text_changes", () => {
    const onChangeText = jest.fn();
    render(<Input label="Email" error="Required" placeholder="you@x.com" onChangeText={onChangeText} />);
    expect(screen.getByText("Email")).toBeTruthy();
    expect(screen.getByText("Required")).toBeTruthy();
    fireEvent.changeText(screen.getByPlaceholderText("you@x.com"), "a@b.c");
    expect(onChangeText).toHaveBeenCalledWith("a@b.c");
  });

  it("calls_the_consumer_focus_and_blur_handlers", () => {
    const onFocus = jest.fn();
    const onBlur = jest.fn();
    render(<Input placeholder="p" onFocus={onFocus} onBlur={onBlur} />);
    fireEvent(screen.getByPlaceholderText("p"), "focus");
    fireEvent(screen.getByPlaceholderText("p"), "blur");
    expect(onFocus).toHaveBeenCalledTimes(1);
    expect(onBlur).toHaveBeenCalledTimes(1);
  });
});

describe("<Avatar />", () => {
  it("shows_the_image_when_a_uri_is_given", () => {
    const { UNSAFE_getByType } = render(<Avatar uri="https://cdn.test/a.jpg" name="ada" />);
    expect(UNSAFE_getByType(require("react-native").Image).props.source).toEqual({ uri: "https://cdn.test/a.jpg" });
  });

  it("falls_back_to_the_uppercased_initial", () => {
    render(<Avatar name=" ada" />);
    expect(screen.getByText("A")).toBeTruthy();
  });

  it("falls_back_to_a_question_mark_with_no_name", () => {
    render(<Avatar />);
    expect(screen.getByText("?")).toBeTruthy();
  });
});

describe("<Avatar /> image failures", () => {
  it("shows_a_retry_state_when_the_image_fails_to_load", () => {
    render(<Avatar uri="https://cdn.test/a.jpg" name="ada" />);
    fireEvent(screen.getByTestId("remote-image"), "error");
    expect(screen.getByLabelText("Retry loading image")).toBeTruthy();
  });
});
