import { render, screen } from "@testing-library/react-native";

import { LineChart } from "../components/LineChart";
import { StatCard } from "../components/StatCard";

describe("<StatCard />", () => {
  it("shows label and value", () => {
    render(<StatCard label="Views" value="1.2K" />);
    expect(screen.getByText("Views")).toBeTruthy();
    expect(screen.getByText("1.2K")).toBeTruthy();
  });
});

describe("<LineChart />", () => {
  const series = [
    { date: "2026-12-01", value: 0 },
    { date: "2026-12-02", value: 4 },
    { date: "2026-12-03", value: 2 },
  ];

  it("renders an accessible chart with first and last date labels", () => {
    render(<LineChart data={series} width={300} height={120} accessibilityLabel="Views chart" />);
    expect(screen.getByLabelText("Views chart")).toBeTruthy();
    expect(screen.getByText("12-01")).toBeTruthy();
    expect(screen.getByText("12-03")).toBeTruthy();
  });

  it("renders without crashing for an all-zero series", () => {
    render(
      <LineChart
        data={series.map((s) => ({ ...s, value: 0 }))}
        width={300}
        height={120}
        accessibilityLabel="Zero chart"
      />,
    );
    expect(screen.getByLabelText("Zero chart")).toBeTruthy();
  });

  it("shows an empty message with no data", () => {
    render(<LineChart data={[]} width={300} height={120} accessibilityLabel="Empty" />);
    expect(screen.getByText("No data yet")).toBeTruthy();
  });
});
