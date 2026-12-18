import type { Category, DownloadCounts, Queue } from "@dlm/protocol";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Records } from "../state/recordStore";
import { GroupsNav, type GroupsNavProps } from "./GroupsNav";

const counts: DownloadCounts = {
  all: 100000,
  queued: 508,
  connecting: 54,
  downloading: 3,
  waiting_retry: 2,
  needs_attention: 7,
  paused: 1900,
  stopped: 31,
  verifying: 1,
  processing: 0,
  completed: 95018,
  failed: 2476,
};

const QUEUES: Records<Queue> = {
  rows: [
    {
      id: 1,
      name: "Downloads",
      priority: "normal",
      max_active: 5,
      enabled: true,
      running: true,
      is_default: true,
      counts: { waiting: 500, active: 60, all: 99_000 },
    },
    {
      id: 2,
      name: "Night",
      priority: "low",
      max_active: 1,
      enabled: true,
      running: false,
      is_default: false,
      counts: { waiting: 8, active: 0, all: 1_000 },
    },
  ],
  phase: "ready",
  failure: null,
};

const CATEGORIES: Records<Category> = {
  rows: [
    {
      id: 1,
      name: "Documents",
      extensions: ["pdf"],
      mime_prefixes: ["application/pdf"],
      is_builtin: true,
      sort_order: 0,
    },
    {
      id: 7,
      name: "Papers",
      extensions: ["tex"],
      mime_prefixes: [],
      is_builtin: false,
      sort_order: 6,
    },
  ],
  phase: "ready",
  failure: null,
};

const NOT_SERVED: Records<never> = { rows: [], phase: "not_served", failure: "unsupported" };

function renderNav(given: Partial<GroupsNavProps> = {}) {
  const asked = {
    choose: vi.fn(),
    chooseQueue: vi.fn(),
    showQueues: vi.fn(),
    chooseCategory: vi.fn(),
  };
  const view = render(
    <nav>
      <GroupsNav
        counts={counts}
        shown="all"
        onChoose={asked.choose}
        queues={QUEUES}
        shownQueue={null}
        onChooseQueue={asked.chooseQueue}
        queuesShown
        onShowQueues={asked.showQueues}
        categories={CATEGORIES}
        category={null}
        onChooseCategory={asked.chooseCategory}
        {...given}
      />
    </nav>,
  );
  return { asked, ...view };
}

/** The groups of the states: the buttons outside the section of the queues. */
function stateButtons(): HTMLElement[] {
  const ofTheQueues = screen.queryByRole("region", { name: "Queues" });
  return screen
    .getAllByRole("button")
    .filter((button) => ofTheQueues === null || !ofTheQueues.contains(button));
}

describe("the groups beside the list", () => {
  it("are seven, each with how many downloads the engine counted for its states", () => {
    renderNav();

    expect(screen.getByRole("button", { name: "All 100,000" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "At work 60" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Waiting 508" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Paused 1,931" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Waits for you 7" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Failed 2,476" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Completed 95,018" })).toBeInTheDocument();
    expect(stateButtons()).toHaveLength(7);
  });

  it("have their names and no numbers until the engine has counted", () => {
    renderNav({ counts: null });

    expect(stateButtons().map((button) => button.textContent)).toEqual([
      "All",
      "At work",
      "Waiting",
      "Paused",
      "Waits for you",
      "Failed",
      "Completed",
    ]);
  });

  it("mark the group the list shows, and none while another view is shown", () => {
    const { rerender } = renderNav({ shown: "paused" });
    expect(screen.getByRole("button", { name: "Paused 1,931" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("button", { name: "All 100,000" })).not.toHaveAttribute("aria-current");

    rerender(
      <nav>
        <GroupsNav
          counts={counts}
          shown={null}
          onChoose={vi.fn()}
          queues={QUEUES}
          shownQueue={null}
          onChooseQueue={vi.fn()}
          queuesShown
          onShowQueues={vi.fn()}
          categories={CATEGORIES}
          category={null}
          onChooseCategory={vi.fn()}
        />
      </nav>,
    );
    for (const button of stateButtons()) {
      expect(button).not.toHaveAttribute("aria-current");
    }
  });

  it("say which group was chosen", async () => {
    const { asked } = renderNav();

    await userEvent.click(screen.getByRole("button", { name: "Failed 2,476" }));

    expect(asked.choose).toHaveBeenCalledExactlyOnceWith("failed");
  });

  describe("the groups of the queues (Phase 6, subphase 6F)", () => {
    it("are one for each queue, with how many of its downloads wait or are at work, and say which is idle", async () => {
      const { asked } = renderNav();
      const queues = screen.getByRole("region", { name: "Queues" });

      expect(within(queues).getByRole("button", { name: "Downloads 560" })).toBeInTheDocument();
      const night = within(queues).getByRole("button", { name: "Night idle 8" });
      expect(night).toHaveAttribute(
        "title",
        "This queue is idle: its downloads wait until it is started.",
      );

      await userEvent.click(night);
      expect(asked.chooseQueue).toHaveBeenCalledExactlyOnceWith(2);
      expect(asked.choose).not.toHaveBeenCalled();
    });

    it("mark the queue the list shows, while no group of the states is marked", () => {
      renderNav({ shown: null, shownQueue: 2 });

      expect(screen.getByRole("button", { name: "Night idle 8" })).toHaveAttribute(
        "aria-current",
        "page",
      );
      for (const button of stateButtons()) {
        expect(button).not.toHaveAttribute("aria-current");
      }
    });

    it("can be hidden and shown again, which the interface remembers", async () => {
      const { asked, rerender } = renderNav();

      await userEvent.click(screen.getByRole("button", { name: "Hide the queues" }));
      expect(asked.showQueues).toHaveBeenCalledExactlyOnceWith(false);

      rerender(
        <nav>
          <GroupsNav
            counts={counts}
            shown="all"
            onChoose={vi.fn()}
            queues={QUEUES}
            shownQueue={null}
            onChooseQueue={vi.fn()}
            queuesShown={false}
            onShowQueues={asked.showQueues}
            categories={CATEGORIES}
            category={null}
            onChooseCategory={vi.fn()}
          />
        </nav>,
      );
      expect(screen.queryByRole("button", { name: "Night idle 8" })).not.toBeInTheDocument();
      await userEvent.click(screen.getByRole("button", { name: "Show the queues" }));
      expect(asked.showQueues).toHaveBeenLastCalledWith(true);
    });

    it("say why the queues could not be read, and keep the queues that were read", () => {
      renderNav({ queues: { ...QUEUES, phase: "failed", failure: "the engine did not answer" } });

      expect(screen.getByRole("alert")).toHaveTextContent(
        "The queues could not be read. the engine did not answer",
      );
      expect(screen.getByRole("button", { name: "Downloads 560" })).toBeInTheDocument();
    });

    it("are not there for an engine that serves no queues, and nor is the filter for one that serves no categories", () => {
      renderNav({ queues: NOT_SERVED, categories: NOT_SERVED });

      expect(screen.queryByRole("region", { name: "Queues" })).not.toBeInTheDocument();
      expect(screen.queryByRole("combobox", { name: "Category" })).not.toBeInTheDocument();
      expect(screen.getAllByRole("button")).toHaveLength(7);
    });
  });

  describe("the filter by category", () => {
    it("offers every category and the downloads of all, and says which was chosen", async () => {
      const { asked } = renderNav();
      const filter = screen.getByRole("combobox", { name: "Category" });

      expect(
        within(filter)
          .getAllByRole("option")
          .map((option) => option.textContent),
      ).toEqual(["Every category", "Documents", "Papers"]);
      await userEvent.selectOptions(filter, "Papers");
      expect(asked.chooseCategory).toHaveBeenCalledExactlyOnceWith(7);
      await userEvent.selectOptions(filter, "Every category");
      expect(asked.chooseCategory).toHaveBeenLastCalledWith(null);
    });

    it("shows the category the list is held to", () => {
      renderNav({ category: 1 });

      expect(screen.getByRole("combobox", { name: "Category" })).toHaveValue("1");
    });
  });
});
