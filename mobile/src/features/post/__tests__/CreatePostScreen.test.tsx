import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";
import * as ImagePicker from "expo-image-picker";

import { CreatePostScreen } from "../screens/CreatePostScreen";

jest.mock("@react-navigation/native", () => ({ useNavigation: () => ({ goBack: jest.fn() }) }));
jest.mock("expo-image-picker", () => ({
  launchImageLibraryAsync: jest.fn(),
  MediaTypeOptions: { Images: "Images" },
}));
const pick = ImagePicker.launchImageLibraryAsync as jest.Mock;

function renderScreen() {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <CreatePostScreen />
    </QueryClientProvider>,
  );
}

beforeEach(() => jest.clearAllMocks());

describe("<CreatePostScreen /> image picker options", () => {
  it("compresses_to_quality_0_7_and_strips_exif", async () => {
    pick.mockResolvedValue({ canceled: true, assets: null });
    renderScreen();
    fireEvent.press(screen.getByText("Tap to choose a photo"));
    await waitFor(() => expect(pick).toHaveBeenCalledTimes(1));
    const options = pick.mock.calls[0][0];
    expect(options.quality).toBe(0.7);
    expect(options.exif).toBe(false);
    expect(options.mediaTypes).toBe("Images");
  });

  it("keeps_the_square_crop_editor", async () => {
    pick.mockResolvedValue({ canceled: true, assets: null });
    renderScreen();
    fireEvent.press(screen.getByText("Tap to choose a photo"));
    await waitFor(() => expect(pick).toHaveBeenCalled());
    expect(pick.mock.calls[0][0]).toMatchObject({ allowsEditing: true, aspect: [1, 1] });
  });
});
