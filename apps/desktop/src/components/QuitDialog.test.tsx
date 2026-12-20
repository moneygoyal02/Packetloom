import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { QuitDialog } from "./QuitDialog";

it.each([
  ["Go back", "cancel"],
  ["Stay in tray", "tray"],
  ["Quit and keep downloading", "keep"],
  ["Quit and resume next time", "quit"],
])("answers %s once with the matching ticket", async (name, decision) => {
  const answer = vi.fn().mockResolvedValue(undefined);
  const dismiss = vi.fn();
  render(
    <QuitDialog
      question={{ active: 2, ticket: 7, tray: true, background: true }}
      answer={answer}
      dismiss={dismiss}
    />,
  );
  expect(screen.getByText(/2 downloads are active/)).toBeVisible();
  const button = screen.getByRole("button", { name });
  fireEvent.click(button);
  fireEvent.click(button);
  await waitFor(() => expect(dismiss).toHaveBeenCalledTimes(1));
  expect(answer).toHaveBeenCalledExactlyOnceWith(7, decision);
});

it("offers no tray without an icon, no engine at work unless the setting says so, and never assumes an unknown count is zero", async () => {
  const answer = vi.fn().mockRejectedValue("Changed");
  const dismiss = vi.fn();
  render(
    <QuitDialog
      question={{ active: null, ticket: 3, tray: false, background: false }}
      answer={answer}
      dismiss={dismiss}
    />,
  );
  expect(screen.queryByText("Stay in tray")).toBeNull();
  expect(screen.queryByText("Quit and keep downloading")).toBeNull();
  expect(screen.getByText(/could not confirm/)).toBeVisible();
  fireEvent.click(screen.getByText("Go back"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Changed");
  expect(dismiss).not.toHaveBeenCalled();
});
