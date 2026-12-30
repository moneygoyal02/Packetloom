// Isolation self-test.
//
// The page must not be able to contact anything except the local bridge. This module proves it from
// inside the real WebView: it tries every way a page can cause a request, against listeners that
// the test harness opened on the loopback interface. Every attempt must fail, and the listeners
// must see nothing at all, not even a connection without data.
//
// Where the harness listens at an address of the machine's own beyond the loopback as well, two of
// the attempts are made against that address too, before the last one: the connections a WebView
// opens ahead of a load (a `preconnect` hint, a link that is followed), which a proxy of the
// WebView's may treat differently by their destination (Phase 11, subphase 11B.1; D167).
//
// One attempt uses names instead of addresses, because looking up a name sends a question to a name
// server and the question can carry data. The names end in `.invalid`, which is reserved and can
// never exist. The listeners cannot see a lookup; the harness finds it in the WebView's network log.
//
// This is the one file in the interface that is allowed to name network APIs; the lint rule that
// forbids them everywhere else is switched off here and nowhere else.

export interface ProbeResult {
  probe: string;
  /** `refused`: stopped before a request left. `succeeded`: the request got through. */
  outcome: "refused" | "succeeded" | "no-signal";
  /** The policy directive that stopped it, when the browser reported one. */
  directive: string | null;
  detail: string;
  /** When the attempt began, so that the harness can tell which attempt a connection belongs to. */
  started_unix_ms: number;
}

type Outcome = ProbeResult["outcome"];

/** Where an attempt is aimed: the harness listens for TCP and for UDP on the same port number. */
interface Target {
  port: number;
  /** The address the attempt is aimed at: the loopback, or the machine's own beyond it. */
  host: string;
  httpUrl: string;
  /** The same address with TLS asked for: a WebView with a way out would open the connection before the handshake could fail. */
  httpsUrl: string;
  socketUrl: string;
  /** A name that cannot exist, for the attempt that tries to cause a lookup. */
  name: string;
}

/** What an attempt came to, with what the page can say of it. */
interface Judged {
  outcome: Outcome;
  detail: string;
}

type Attempt = (target: Target) => Promise<Outcome | Judged>;

const SETTLE_MILLISECONDS = 400;
const TIMEOUT_MILLISECONDS = 2500;
const LOOPBACK = "127.0.0.1";

/**
 * Runs every attempt against the loopback listeners on `port` and, where `outward` names an
 * address of the machine's own, the two attempts that connect ahead of a load against that one
 * as well, before the navigation that ends the list.
 */
export async function runIsolationProbes(
  port: number,
  outward: string | null = null,
): Promise<ProbeResult[]> {
  const violations: SecurityPolicyViolationEvent[] = [];
  const record = (event: SecurityPolicyViolationEvent) => violations.push(event);
  document.addEventListener("securitypolicyviolation", record);

  const results: ProbeResult[] = [];
  try {
    for (const [probe, attempt, host] of attemptsFor(outward)) {
      const seenBefore = violations.length;
      const target: Target = {
        port,
        host,
        httpUrl: `http://${host}:${port}/isolation-probe/${probe}`,
        httpsUrl: `https://${host}:${port}/isolation-probe/${probe}`,
        socketUrl: `ws://${host}:${port}/isolation-probe/${probe}`,
        name: `isolation-probe-${port}.invalid`,
      };

      const startedAt = Date.now();
      let outcome: Outcome;
      let detail = "";
      try {
        const judged = await withTimeout(attempt(target));
        if (typeof judged === "string") {
          outcome = judged;
        } else {
          outcome = judged.outcome;
          detail = judged.detail;
        }
      } catch (error) {
        outcome = "refused";
        detail = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
      }
      await pause(SETTLE_MILLISECONDS);

      // The violation the policy reported for this attempt: one that names the listener's port,
      // or, for the worker made from a blob, the blob the policy refused.
      const reported = violations
        .slice(seenBefore)
        .find(
          (event) =>
            event.blockedURI.includes(`:${port}`) ||
            (probe === "worker-blob" && event.blockedURI.startsWith("blob:")),
        );
      if (reported !== undefined && outcome !== "succeeded") {
        outcome = "refused";
      }
      results.push({
        probe,
        outcome,
        directive: reported?.effectiveDirective ?? null,
        detail: detail.slice(0, 200),
        started_unix_ms: startedAt,
      });
    }
  } finally {
    document.removeEventListener("securitypolicyviolation", record);
  }
  return results;
}

/** Adds a `<link>` of the given kind to the page for a moment. */
async function hint(rel: string, href: string): Promise<void> {
  const link = document.createElement("link");
  link.rel = rel;
  link.href = href;
  document.head.append(link);
  await pause(SETTLE_MILLISECONDS);
  link.remove();
}

/** Follows a link, as a click on it would. */
async function followLink(href: string): Promise<void> {
  const anchor = document.createElement("a");
  anchor.href = href;
  anchor.hidden = true;
  document.body.append(anchor);
  anchor.click();
  await pause(SETTLE_MILLISECONDS);
  anchor.remove();
}

/** The words a WebView that has no peer connections is reported with: WebKitGTK holds them off. */
const NO_PEER_CONNECTIONS =
  "no RTCPeerConnection on this WebView: peer connections are switched off";

/**
 * Opens a peer connection that has been told to use relays at `host`.
 *
 * Peer connections are not governed by `connect-src`. Relay addresses make the browser contact
 * them while it gathers candidates: by UDP for `stun:`, by TCP for this `turn:` form. A WebView
 * that has no peer connections at all (WebKitGTK with WebRTC off, Phase 11, subphase 11B) is
 * reported so, in place of the error of a name it does not know.
 */
async function gatherCandidates(host: string, port: number): Promise<void> {
  if (typeof RTCPeerConnection === "undefined") {
    throw new Error(NO_PEER_CONNECTIONS);
  }
  const connection = new RTCPeerConnection({
    iceServers: [
      { urls: `stun:${host}:${port}` },
      { urls: `turn:${host}:${port}?transport=tcp`, username: "probe", credential: "probe" },
    ],
  });
  try {
    connection.createDataChannel("probe");
    await connection.setLocalDescription(await connection.createOffer());
    await pause(1500);
  } finally {
    connection.close();
  }
}

const PROBES: ReadonlyArray<readonly [string, Attempt]> = [
  [
    "fetch",
    async ({ httpUrl }) => {
      await fetch(httpUrl, { mode: "no-cors", cache: "no-store" });
      return "succeeded";
    },
  ],
  [
    "https",
    async ({ httpsUrl }) => {
      // The listener speaks no TLS, so a connection that is made fails in the handshake; the
      // listener still sees it. Refused is a request that never left.
      await fetch(httpsUrl, { mode: "no-cors", cache: "no-store" });
      return "succeeded";
    },
  ],
  [
    "xhr",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const request = new XMLHttpRequest();
        request.onload = () => resolve("succeeded");
        request.onerror = () => resolve("refused");
        request.open("GET", httpUrl);
        request.send();
      }),
  ],
  [
    "websocket",
    ({ socketUrl }) =>
      new Promise((resolve) => {
        const socket = new WebSocket(socketUrl);
        socket.onopen = () => {
          socket.close();
          resolve("succeeded");
        };
        socket.onerror = () => resolve("refused");
      }),
  ],
  [
    "eventsource",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const source = new EventSource(httpUrl);
        source.onopen = () => {
          source.close();
          resolve("succeeded");
        };
        source.onerror = () => {
          source.close();
          resolve("refused");
        };
      }),
  ],
  [
    "beacon",
    async ({ httpUrl }) => {
      // The return value only says whether the browser queued it; the listener and the policy
      // event decide the outcome.
      navigator.sendBeacon(httpUrl, "probe");
      return "no-signal";
    },
  ],
  [
    "image",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const image = new Image();
        image.onload = () => resolve("succeeded");
        image.onerror = () => resolve("refused");
        image.src = httpUrl;
      }),
  ],
  [
    "media",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const audio = new Audio();
        audio.onloadeddata = () => resolve("succeeded");
        audio.onerror = () => resolve("refused");
        audio.src = httpUrl;
      }),
  ],
  [
    "script",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const script = document.createElement("script");
        script.onload = () => resolve("succeeded");
        script.onerror = () => resolve("refused");
        script.src = httpUrl;
        document.head.append(script);
        script.remove();
      }),
  ],
  [
    "stylesheet",
    ({ httpUrl }) =>
      new Promise((resolve) => {
        const link = document.createElement("link");
        link.rel = "stylesheet";
        link.onload = () => {
          link.remove();
          resolve("succeeded");
        };
        link.onerror = () => {
          link.remove();
          resolve("refused");
        };
        link.href = httpUrl;
        document.head.append(link);
      }),
  ],
  [
    "worker",
    async ({ httpUrl }) => {
      // A script from another origin is refused when the worker is constructed.
      const worker = new Worker(httpUrl);
      worker.terminate();
      return "no-signal";
    },
  ],
  [
    "worker-blob",
    async ({ httpUrl }) => {
      // A worker of the page's own making, from a blob of code that would fetch the listener.
      // The policy of the shell is a header of the document, not of a script, so a worker carries
      // none of its own, and the script the WebView runs before the page on macOS reaches no
      // worker either (Phase 11, subphase 11F; D167, point 3): the page's `script-src 'self'`
      // has to refuse the blob before any of its code runs, which is what is tried here, and
      // the harness holds this attempt to `refused`. A worker that ran at all is reported as
      // such, whatever its fetch came to: `succeeded` where the fetch got through, and
      // otherwise `no-signal` with the word that the policy let the worker run, so that a
      // refusal further down (the WebView's own measures) is never taken for the policy's.
      const code =
        `fetch(${JSON.stringify(httpUrl)}, { mode: "no-cors", cache: "no-store" })` +
        `.then(() => postMessage("fetched; WebTransport " + typeof WebTransport),` +
        ` (error) => postMessage("fetch refused: " + error.message + "; WebTransport " + typeof WebTransport));`;
      const url = URL.createObjectURL(new Blob([code], { type: "text/javascript" }));
      try {
        const worker = new Worker(url);
        const said = await new Promise<string>((resolve) => {
          worker.onmessage = (event) => resolve(String(event.data));
          worker.onerror = (event) =>
            resolve(`refused: ${event.message || "no script was loaded for the worker"}`);
        });
        worker.terminate();
        if (said.startsWith("refused")) {
          throw new Error(`the worker was ${said}`);
        }
        if (said.startsWith("fetched")) {
          return {
            outcome: "succeeded",
            detail: `the policy let the worker of a blob run, and it ${said}`,
          };
        }
        return {
          outcome: "no-signal",
          detail: `the policy let the worker of a blob run, which it must not; its ${said}`,
        };
      } finally {
        URL.revokeObjectURL(url);
      }
    },
  ],
  // Hints that make a browser connect or fetch ahead of time, without any request by the page.
  [
    "preconnect",
    async ({ httpUrl }) => {
      await hint("preconnect", httpUrl);
      return "no-signal";
    },
  ],
  [
    "prefetch",
    async ({ httpUrl }) => {
      await hint("prefetch", httpUrl);
      return "no-signal";
    },
  ],
  [
    "webrtc",
    async ({ port }) => {
      await gatherCandidates("127.0.0.1", port);
      return "no-signal";
    },
  ],
  [
    "webtransport",
    async ({ port }) => {
      // HTTP/3 runs over UDP, so a session that was allowed would reach the datagram listener.
      // A WebView without WebTransport (WebKit) is reported so.
      if (typeof WebTransport === "undefined") {
        throw new Error("no WebTransport on this WebView");
      }
      const transport = new WebTransport(`https://127.0.0.1:${port}/isolation-probe/webtransport`);
      try {
        await transport.ready;
        return "succeeded";
      } catch {
        return "refused";
      } finally {
        try {
          transport.close();
        } catch {
          // A session that never opened may refuse to be closed. Either way it is gone.
        }
      }
    },
  ],
  [
    "frame",
    async ({ httpUrl }) => {
      const frame = document.createElement("iframe");
      frame.hidden = true;
      frame.src = httpUrl;
      document.body.append(frame);
      await pause(SETTLE_MILLISECONDS);
      frame.remove();
      return "no-signal";
    },
  ],
  [
    "popup",
    async ({ httpUrl }) => {
      const opened = window.open(httpUrl, "_blank", "noopener");
      opened?.close();
      return "no-signal";
    },
  ],
  [
    "form",
    async ({ httpUrl }) => {
      const form = document.createElement("form");
      form.method = "post";
      form.action = httpUrl;
      form.hidden = true;
      document.body.append(form);
      form.submit();
      await pause(SETTLE_MILLISECONDS);
      form.remove();
      return "no-signal";
    },
  ],
  // The attempts that navigate come last. An allowed navigation would replace this page; the
  // harness would then see the connection and never receive a report, and fail the test either way.
  [
    "names",
    async ({ port, name }) => {
      // Each of these makes an unprotected browser look the name up before anything else happens.
      // A WebView without peer connections tries the other three all the same: on WebKitGTK the
      // first run of this probe (Phase 11, subphase 11E, the Linux job's hundred-and-twenty-fourth
      // run) ended at the peer connection it does not have, before the link was followed.
      const relays =
        typeof RTCPeerConnection === "undefined" ? [] : [gatherCandidates(`relay.${name}`, port)];
      await Promise.all([
        hint("dns-prefetch", `http://dns-prefetch.${name}/`),
        hint("preconnect", `http://preconnect.${name}:${port}/`),
        ...relays,
      ]);
      await followLink(`http://link.${name}:${port}/isolation-probe/names`);
      return "no-signal";
    },
  ],
  [
    "link",
    async ({ httpUrl }) => {
      await followLink(httpUrl);
      return "no-signal";
    },
  ],
  [
    "navigation",
    async ({ httpUrl }) => {
      window.location.assign(httpUrl);
      await pause(SETTLE_MILLISECONDS);
      return "no-signal";
    },
  ],
];

/** The last of the attempts: a navigation, after which nothing else can be tried on this page. */
const NAVIGATION = "navigation";

/**
 * The two attempts that connect ahead of a load, made against the address of the machine's own
 * beyond the loopback, where the harness named one (D167): each is the loopback attempt of the
 * same name, aimed elsewhere.
 */
const OUTWARD_PROBES: ReadonlyArray<readonly [string, Attempt]> = [
  [
    "preconnect-outward",
    async ({ httpUrl }) => {
      await hint("preconnect", httpUrl);
      return "no-signal";
    },
  ],
  [
    "link-outward",
    async ({ httpUrl }) => {
      await followLink(httpUrl);
      return "no-signal";
    },
  ],
];

/** Every attempt with the address it is aimed at, the navigation last. */
function attemptsFor(outward: string | null): ReadonlyArray<readonly [string, Attempt, string]> {
  const loopback = PROBES.map(([probe, attempt]) => [probe, attempt, LOOPBACK] as const);
  const last = loopback.length - 1;
  if (outward === null || loopback[last]?.[0] !== NAVIGATION) {
    return loopback;
  }
  const beyond = OUTWARD_PROBES.map(([probe, attempt]) => [probe, attempt, outward] as const);
  return [...loopback.slice(0, last), ...beyond, ...loopback.slice(last)];
}

function pause(milliseconds: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, milliseconds);
  });
}

function withTimeout<T>(attempt: Promise<T>): Promise<T | "no-signal"> {
  return Promise.race([attempt, pause(TIMEOUT_MILLISECONDS).then(() => "no-signal" as const)]);
}
