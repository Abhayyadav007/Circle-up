import { fireEvent, render, screen } from "@testing-library/react-native";

import { ComingSoonSheet } from "../ComingSoonSheet";

describe("<ComingSoonSheet />", () => {
  it("shows_coming_soon_only_when_visible", () => {
    const { rerender } = render(<ComingSoonSheet visible={false} onClose={jest.fn()} />);
    expect(screen.queryByText("Coming soon")).toBeNull();

    rerender(<ComingSoonSheet visible onClose={jest.fn()} />);
    expect(screen.getByText("Coming soon")).toBeTruthy();
  });

  it("calls_onClose_from_backdrop_and_button", () => {
    const onClose = jest.fn();
    render(<ComingSoonSheet visible onClose={onClose} />);

    fireEvent.press(screen.getByLabelText("Close"));
    fireEvent.press(screen.getByText("Got it"));
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
