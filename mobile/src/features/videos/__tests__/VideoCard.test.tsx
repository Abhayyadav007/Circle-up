import { fireEvent, render, screen } from "@testing-library/react-native";

import { makeVideo } from "@/test/fixtures";

import { VideoCard } from "../components/VideoCard";

describe("<VideoCard />", () => {
  it("video_card_shows_thumbnail_title_author", () => {
    render(<VideoCard video={makeVideo()} onPress={jest.fn()} />);
    expect(screen.getByLabelText("Thumbnail").props.source).toEqual({ uri: "https://cdn.test/v1.jpg" });
    expect(screen.getByText("Learning Rust")).toBeTruthy();
    expect(screen.getByText(/Ada L/)).toBeTruthy();
    expect(screen.getByText("3:05")).toBeTruthy();
    expect(screen.getByText(/1\.2K views/)).toBeTruthy();
  });

  it("falls_back_to_username_and_placeholder_without_thumbnail", () => {
    const v = makeVideo({ thumbnail_url: null, author: { ...makeVideo().author, display_name: null } });
    render(<VideoCard video={v} onPress={jest.fn()} />);
    expect(screen.queryByLabelText("Thumbnail")).toBeNull();
    expect(screen.getByTestId("remote-image-placeholder")).toBeTruthy();
    expect(screen.getByText(/ada/)).toBeTruthy();
  });

  it("calls_onPress_with_the_video", () => {
    const onPress = jest.fn();
    const v = makeVideo();
    render(<VideoCard video={v} onPress={onPress} />);
    fireEvent.press(screen.getByText("Learning Rust"));
    expect(onPress).toHaveBeenCalledWith(v);
  });

  it("opens_the_author_profile", () => {
    const onPressAuthor = jest.fn();
    render(<VideoCard video={makeVideo()} onPress={jest.fn()} onPressAuthor={onPressAuthor} />);
    fireEvent.press(screen.getByLabelText("Open ada's profile"));
    expect(onPressAuthor).toHaveBeenCalledWith("ada");
  });
});
