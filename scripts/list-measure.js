// Included only in the isolated S12 benchmark. No app APIs or OS input.
// Measure from a DOM action to the frame following the first matching render.
const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
const grid = () => document.getElementById("downloads-grid");
const rows = () => grid()?.querySelectorAll("[data-position]") ?? [];
const total = () => Number(grid()?.getAttribute("aria-rowcount")) - 1;
const ready = () => !grid()?.querySelector('[aria-busy="true"]');
async function until(predicate) {
  const start = performance.now();
  while (!predicate()) {
    if (performance.now() - start > 15000) throw Error("render deadline");
    await frame();
  }
  await frame();
}
async function measure() {
  await until(
    () => total() === 100000 && rows()[0]?.textContent.includes("sample-099999.bin") && ready(),
  );
  const note = document.createElement("output");
  note.id = "bench-result";
  document.body.append(note);
  function report(data) {
    note.setAttribute("aria-label", JSON.stringify(data));
    note.textContent = "List benchmark";
  }
  const reportData = { firstMs: performance.now(), initial: rows().length, max: 0, samples: [] };
  report({ stage: "ready" });
  // A short pause for the external private-byte reading.
  await new Promise((resolve) => setTimeout(resolve, 3000));
  const target = grid();
  // Same renderer, records and scroll positions, no forced garbage collection.
  for (let cycle = 1; cycle <= 4; cycle++) {
    for (let page = 1; page <= 1000; page++) {
      const position = page * 90;
      const start = performance.now();
      target.scrollTop = position * 28;
      await until(
        () =>
          document.getElementById(`downloads-row-${position}`)?.textContent.includes("sample-") &&
          ready(),
      );
      const count = rows().length;
      if (count > 100) throw Error("row bound exceeded");
      reportData.max = Math.max(reportData.max, count);
      if (cycle === 1) reportData.samples.push(Math.round((performance.now() - start) * 10) / 10);
    }
    reportData.final = rows().length;
    report({ stage: `paged_${cycle}` });
    await new Promise((resolve) => setTimeout(resolve, 3000));
    target.scrollTop = 0;
    await until(() => rows()[0]?.textContent.includes("sample-099999.bin") && ready());
    await new Promise((resolve) => setTimeout(resolve, 30000));
    report({ stage: `rest_${cycle}` });
    await new Promise((resolve) => setTimeout(resolve, 3000));
  }
  const times = {};
  const timed = async (name, action, check) => {
    const start = performance.now();
    action();
    await frame();
    await until(check);
    times[name] = Math.round((performance.now() - start) * 10) / 10;
  };
  for (const key of ["name", "size", "state", "completed", "added"]) {
    const head = document.getElementById(`downloads-head-${key}`);
    await timed(
      `sort_${key}`,
      () => head.querySelector("button").click(),
      () =>
        head.getAttribute("aria-sort") !== "none" &&
        total() === 100000 &&
        ready() &&
        rows()[0]?.dataset.position === "0",
    );
  }
  const groups = [...document.querySelectorAll("nav button")];
  if (groups.length !== 7) throw Error("group count");
  for (const index of [1, 2, 3, 4, 5, 6, 0]) {
    const group = groups[index];
    const expected = index === 0 || index === 3 ? 100000 : 0;
    await timed(
      `group_${index}`,
      () => group.click(),
      () =>
        group.getAttribute("aria-current") === "page" &&
        total() === expected &&
        ready() &&
        (expected
          ? rows().length > 0
          : document.body.textContent.includes("No download is in this group.")),
    );
  }
  const field = document.querySelector('input[type="search"]');
  await timed(
    "search",
    () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(
        field,
        "sample-045678.bin",
      );
      field.dispatchEvent(new Event("input", { bubbles: true }));
    },
    () => total() === 1 && rows()[0]?.textContent.includes("sample-045678.bin"),
  );
  report({ stage: "done", ...reportData, times });
}
void measure().catch((error) => {
  const failure = document.createElement("output");
  failure.id = "bench-error";
  failure.setAttribute("aria-label", String(error));
  failure.textContent = "Benchmark stopped";
  document.body.append(failure);
});
