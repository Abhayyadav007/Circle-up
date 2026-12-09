import { act, fireEvent, render, screen } from "@testing-library/react-native";

import { VideoPlayer } from "../components/VideoPlayer";

jest.mock("expo-av", () => require("@/test/expoAvMock"));

const video = () => screen.getByTestId("expo-av-video");

describe("<VideoPlayer />", () => {
  it("plays_the_hls_url", () => {
    render(<VideoPlayer hlsUrl="https://cdn.test/a.m3u8" autoplay loop />);
    expect(video().props.source).toEqual({ uri: "https://cdn.test/a.m3u8" });
    expect(video().props.shouldPlay).toBe(true);
    expect(video().props.isLooping).toBe(true);
  });

  it("follows_autoplay_changes_so_a_pager_can_pause_it", () => {
    const { rerender } = render(<VideoPlayer hlsUrl="x" autoplay />);
    rerender(<VideoPlayer hlsUrl="x" autoplay={false} />);
    expect(video().props.shouldPlay).toBe(false);
  });

  it("reports_progress_from_playback_status", () => {
    const onProgress = jest.fn();
    render(<VideoPlayer hlsUrl="x" autoplay onProgress={onProgress} />);
    act(() => {
      video().props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 4000, durationMillis: 60000 });
    });
    expect(onProgress).toHaveBeenCalledWith({ positionMs: 4000, durationMs: 60000 });
  });

  it("ignores_unloaded_status_updates", () => {
    const onProgress = jest.fn();
    render(<VideoPlayer hlsUrl="x" autoplay onProgress={onProgress} />);
    act(() => {
      video().props.onPlaybackStatusUpdate({ isLoaded: false });
    });
    expect(onProgress).not.toHaveBeenCalled();
  });

  it("shows_error_with_retry_that_remounts_the_player", () => {
    render(<VideoPlayer hlsUrl="x" autoplay />);
    act(() => {
      video().props.onError("boom");
    });
    expect(screen.getByText("This video can't be played right now.")).toBeTruthy();
    expect(screen.queryByTestId("expo-av-video")).toBeNull();
    fireEvent.press(screen.getByText("Try again"));
    expect(screen.getByTestId("expo-av-video")).toBeTruthy();
  });

  it("shows_unavailable_message_without_hls_url", () => {
    render(<VideoPlayer hlsUrl={null} autoplay />);
    expect(screen.queryByTestId("expo-av-video")).toBeNull();
    expect(screen.getByText("Video unavailable")).toBeTruthy();
  });
});
