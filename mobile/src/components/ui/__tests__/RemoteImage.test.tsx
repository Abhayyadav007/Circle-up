import { fireEvent, render, screen } from "@testing-library/react-native";

import { RemoteImage } from "../RemoteImage";

const uri = "https://cdn.test/a.jpg";

describe("<RemoteImage />", () => {
  it("shows_a_placeholder_while_loading_then_hides_it_on_load", () => {
    render(<RemoteImage uri={uri} />);
    expect(screen.getByTestId("remote-image-placeholder")).toBeTruthy();
    fireEvent(screen.getByTestId("remote-image"), "load");
    expect(screen.queryByTestId("remote-image-placeholder")).toBeNull();
    expect(screen.queryByText("Retry")).toBeNull();
  });

  it("requests_the_given_uri", () => {
    render(<RemoteImage uri={uri} />);
    expect(screen.getByTestId("remote-image").props.source).toEqual({ uri });
  });

  it("shows_a_retry_affordance_instead_of_a_blank_box_on_error", () => {
    render(<RemoteImage uri={uri} />);
    fireEvent(screen.getByTestId("remote-image"), "error");
    expect(screen.getByText("Couldn't load image")).toBeTruthy();
    expect(screen.getByLabelText("Retry loading image")).toBeTruthy();
    expect(screen.queryByTestId("remote-image")).toBeNull();
  });

  it("retry_remounts_the_image_and_returns_to_loading", () => {
    render(<RemoteImage uri={uri} />);
    fireEvent(screen.getByTestId("remote-image"), "error");
    fireEvent.press(screen.getByLabelText("Retry loading image"));
    expect(screen.getByTestId("remote-image")).toBeTruthy();
    expect(screen.getByTestId("remote-image-placeholder")).toBeTruthy();
    expect(screen.queryByText("Couldn't load image")).toBeNull();
  });

  it("a_retry_that_succeeds_clears_the_placeholder", () => {
    render(<RemoteImage uri={uri} />);
    fireEvent(screen.getByTestId("remote-image"), "error");
    fireEvent.press(screen.getByLabelText("Retry loading image"));
    fireEvent(screen.getByTestId("remote-image"), "load");
    expect(screen.queryByTestId("remote-image-placeholder")).toBeNull();
  });

  it("a_new_uri_resets_a_previous_failure", () => {
    const { rerender } = render(<RemoteImage uri={uri} />);
    fireEvent(screen.getByTestId("remote-image"), "error");
    rerender(<RemoteImage uri="https://cdn.test/b.jpg" />);
    expect(screen.getByTestId("remote-image").props.source).toEqual({ uri: "https://cdn.test/b.jpg" });
    expect(screen.queryByText("Couldn't load image")).toBeNull();
  });

  it("renders_only_the_neutral_placeholder_with_no_uri_and_never_fails", () => {
    render(<RemoteImage uri={null} />);
    expect(screen.getByTestId("remote-image-placeholder")).toBeTruthy();
    expect(screen.queryByTestId("remote-image")).toBeNull();
    expect(screen.queryByText("Couldn't load image")).toBeNull();
  });

  it("forwards_the_accessibility_label_to_the_image", () => {
    render(<RemoteImage uri={uri} accessibilityLabel="Thumbnail" />);
    expect(screen.getByLabelText("Thumbnail")).toBeTruthy();
  });

  it("applies_the_caller_style_to_the_box", () => {
    render(<RemoteImage uri={uri} style={{ width: 40, height: 40, borderRadius: 20 }} />);
    const box = screen.getByTestId("remote-image-box");
    expect(box.props.style).toEqual(expect.arrayContaining([expect.objectContaining({ borderRadius: 20 })]));
  });
});
