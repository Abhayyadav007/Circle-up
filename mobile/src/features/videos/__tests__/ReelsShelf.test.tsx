import { fireEvent, render, screen } from "@testing-library/react-native";

import { makeVideo } from "@/test/fixtures";

import { ReelsShelf } from "../components/ReelsShelf";

const reels = [
  makeVideo({ id: "r1", kind: "reel", title: "First reel" }),
  makeVideo({ id: "r2", kind: "reel", title: "" }),
];

describe("<ReelsShelf />", () => {
  it("shelf_opens_reels_pager_at_the_tapped_reel", () => {
    const onOpenReel = jest.fn();
    render(<ReelsShelf reels={reels} onOpenReel={onOpenReel} />);
    fireEvent.press(screen.getByLabelText("Open reel 2"));
    expect(onOpenReel).toHaveBeenCalledWith("r2");
  });

  it("renders_one_tile_per_reel_with_a_heading", () => {
    render(<ReelsShelf reels={reels} onOpenReel={jest.fn()} />);
    expect(screen.getByText("Reels")).toBeTruthy();
    expect(screen.getByLabelText("Open reel 1")).toBeTruthy();
    expect(screen.getByLabelText("Open reel 2")).toBeTruthy();
  });

  it("renders_nothing_when_there_are_no_reels", () => {
    render(<ReelsShelf reels={[]} onOpenReel={jest.fn()} />);
    expect(screen.queryByText("Reels")).toBeNull();
  });
});
