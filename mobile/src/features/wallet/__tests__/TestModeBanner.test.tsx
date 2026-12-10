import { render, screen } from "@testing-library/react-native";

import { TestModeBanner } from "../components/TestModeBanner";

describe("<TestModeBanner />", () => {
  it("states clearly that no real money is involved", () => {
    render(<TestModeBanner />);
    expect(screen.getByText("TEST MODE")).toBeTruthy();
    expect(screen.getByText(/no real money/i)).toBeTruthy();
    expect(screen.getByRole("alert")).toBeTruthy();
  });
});
