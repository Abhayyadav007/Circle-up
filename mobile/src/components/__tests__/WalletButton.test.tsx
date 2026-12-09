import { fireEvent, render, screen } from "@testing-library/react-native";

import { WalletButton } from "../WalletButton";

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ navigate: mockNavigate }),
}));

describe("<WalletButton />", () => {
  it("opens the Wallet screen instead of a coming-soon sheet", () => {
    render(<WalletButton />);
    fireEvent.press(screen.getByLabelText("Wallet"));
    expect(mockNavigate).toHaveBeenCalledWith("Wallet");
    expect(screen.queryByText(/coming soon/i)).toBeNull();
  });
});
