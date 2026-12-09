import { render, screen } from "@testing-library/react-native";

import { PlaceholderScreen } from "../screens/PlaceholderScreen";

describe("<PlaceholderScreen />", () => {
  it("placeholder_sections_show_coming_soon", () => {
    render(
      <PlaceholderScreen
        route={{ key: "k", name: "StudioPlaceholder", params: { title: "Live", project: "Live streaming (project 2)" } }}
        navigation={undefined as never}
      />,
    );
    expect(screen.getByText("Live")).toBeTruthy();
    expect(screen.getByText("Coming with Live streaming (project 2)")).toBeTruthy();
  });
});
