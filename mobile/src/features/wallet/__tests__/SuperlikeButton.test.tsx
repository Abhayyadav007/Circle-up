import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";

import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { SuperlikeButton } from "../components/SuperlikeButton";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const navigate = jest.fn();
const nav = { navigate } as never;

function renderButton(props: Partial<React.ComponentProps<typeof SuperlikeButton>> = {}) {
  return renderWithProviders(
    <NavigationContext.Provider value={nav}>
      <SuperlikeButton contentType="video" contentId="v1" {...props} />
    </NavigationContext.Provider>,
  );
}

const ok = { id: "s1", amount_minor: 5000, fee_minor: 500, creator_amount_minor: 4500, wallet_balance_minor: 15_000, created_at: "x" };

beforeEach(() => {
  http.reset();
  navigate.mockClear();
  http.on("GET", "/superlikes/video/v1/summary", { count: 3, total_units: 7, viewer_count: 1 });
});

describe("<SuperlikeButton />", () => {
  it("shows the superlike count badge", async () => {
    renderButton();
    expect(await screen.findByText("3")).toBeTruthy();
    expect(screen.getByLabelText("Superlike")).toBeTruthy();
  });

  it("works without a summary (count hidden) when the summary call fails", async () => {
    http.fail("GET", "/superlikes/video/v1/summary", 500);
    const { client } = renderButton();
    expect(screen.getByLabelText("Superlike")).toBeTruthy();
    await waitFor(() => expect(client.isFetching()).toBe(0));
    expect(screen.queryByText("NaN")).toBeNull();
  });

  it("opens a tier picker with amounts, the test-mode banner and the creator's share", async () => {
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    expect(await screen.findByText("1x · ₹10.00")).toBeTruthy();
    expect(screen.getByText("5x · ₹50.00")).toBeTruthy();
    expect(screen.getByText("10x · ₹100.00")).toBeTruthy();
    expect(screen.getByText("TEST MODE")).toBeTruthy();
    expect(screen.getByText(/90% goes to the creator/)).toBeTruthy();
  });

  it("sends the chosen tier with an idempotency key, then confirms and refreshes the count", async () => {
    http.on("POST", "/superlikes", ok);
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    http.on("GET", "/superlikes/video/v1/summary", { count: 4, total_units: 12, viewer_count: 2 });
    fireEvent.press(await screen.findByText("5x · ₹50.00"));

    expect(await screen.findByText("Superlike sent")).toBeTruthy();
    const call = http.callsTo("POST", "/superlikes")[0]!;
    expect(call.body).toEqual({ content_type: "video", content_id: "v1", tier: 5 });
    expect(call.headers!["Idempotency-Key"]).toBeTruthy();
    expect(screen.getByText("Balance ₹150.00")).toBeTruthy();
    expect(await screen.findByText("4")).toBeTruthy();
  });

  it("ignores a double tap on a tier (one request)", async () => {
    http.on("POST", "/superlikes", ok);
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    const tier = await screen.findByText("1x · ₹10.00");
    await act(async () => {
      fireEvent.press(tier);
      fireEvent.press(tier);
    });
    await screen.findByText("Superlike sent");
    expect(http.callsTo("POST", "/superlikes")).toHaveLength(1);
  });

  it("offers a top-up when the balance is insufficient", async () => {
    http.fail("POST", "/superlikes", 409, "insufficient funds", "insufficient_funds");
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    fireEvent.press(await screen.findByText("10x · ₹100.00"));
    expect(await screen.findByText("Not enough balance")).toBeTruthy();
    fireEvent.press(screen.getByText("Top up"));
    expect(navigate).toHaveBeenCalledWith("TopUp");
  });

  it("shows server rejections such as superliking your own content", async () => {
    http.fail("POST", "/superlikes", 400, "you can't superlike your own content");
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    fireEvent.press(await screen.findByText("1x · ₹10.00"));
    expect(await screen.findByText("you can't superlike your own content")).toBeTruthy();
  });

  it("reuses the same key when retrying the same tier after a failure", async () => {
    http.fail("POST", "/superlikes", 500, "boom");
    renderButton();
    await screen.findByText("3");
    fireEvent.press(screen.getByLabelText("Superlike"));
    fireEvent.press(await screen.findByText("1x · ₹10.00"));
    await screen.findByText("boom");
    http.on("POST", "/superlikes", ok);
    fireEvent.press(screen.getByText("1x · ₹10.00"));
    await screen.findByText("Superlike sent");
    const [a, b] = http.callsTo("POST", "/superlikes");
    expect(a!.headers!["Idempotency-Key"]).toBe(b!.headers!["Idempotency-Key"]);
  });

  it("uses the post content type for posts", async () => {
    http.on("GET", "/superlikes/post/p1/summary", { count: 0, total_units: 0, viewer_count: 0 });
    http.on("POST", "/superlikes", ok);
    renderButton({ contentType: "post", contentId: "p1" });
    await screen.findByText("0");
    fireEvent.press(screen.getByLabelText("Superlike"));
    fireEvent.press(await screen.findByText("1x · ₹10.00"));
    await screen.findByText("Superlike sent");
    expect(http.callsTo("POST", "/superlikes")[0]!.body).toMatchObject({ content_type: "post", content_id: "p1" });
  });
});
