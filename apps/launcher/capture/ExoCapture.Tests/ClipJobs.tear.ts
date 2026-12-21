import path from "node:path";
import { fileURLToPath } from "node:url";
import { assert, choice, expect, host, test, type Choice } from "@anomaly/tear/mbt";
import { BridgeWorker } from "../../tools/tear-bridge";

const kinds = ["export", "shrink", "concat", "trim"] as const;
type Kind = (typeof kinds)[number];
type Act =
  | { op: "request"; kind: Kind; convert?: boolean }
  | { op: "cancel"; kind: "shrink" | "concat" }
  | { op: "gameStart" | "gameStop" | "recordStart" | "recordStop" | "close" | "complete" }
  | { op: "retry" };
type Job = { id: number; kind: Kind; convert?: boolean };
type Command = Act & Partial<Job>;
interface Snap {
  attempts: number[];
  hasSamples: boolean;
  intact: boolean;
  recording: boolean;
  running: Kind[];
  staging: number;
  cancelled: boolean;
  outputs: string[];
}
interface State {
  game: boolean;
  recording: boolean;
  closed: boolean;
  active: Job | null;
  retry: Job | null;
  attempts: number[];
  outputs: string[];
  expected: Record<string, string>;
}

const worker = new BridgeWorker(
  path.join(path.dirname(fileURLToPath(import.meta.url)), "bin", "x64", "Release", "net11.0-windows", "win-x64", "ExoCapture.Tests.exe"),
  "ExoCapture.Tests.ClipJobsBridge",
);
const capture = host<BridgeWorker, Command, string, Snap>({
  open: async () => {
    await worker.request({ cmd: "open" });
    return worker;
  },
  act: (bridge, action) => bridge.request<string>({ cmd: "act", ...action }),
  observe: (bridge) => bridge.request<Snap>({ cmd: "observe" }),
  close: async (bridge) => {
    await bridge.request({ cmd: "close" });
  },
});

const maxSteps = 16;
const suffix = { export: " full.mp4", shrink: ".shrink.mp4", concat: " joined.mp4", trim: " trim.mp4" };

function finish(s: State, interrupt: boolean): string {
  const job = s.active;
  if (!job) return "idle";
  s.active = null;
  if (interrupt && job.kind !== "trim") {
    if (s.attempts[job.id] === 1) s.retry = job;
    return "cancelled";
  }
  const output = job.id + suffix[job.kind];
  s.outputs.push(output);
  return output;
}

export default test<Act, State, { capture: typeof capture }>({
  id: "capture-clip-jobs",
  description: "Overlap controller requests while a worker holds real MP4 staging files; retry a refused or interrupted input once.",
  maxSteps,
  concurrency: 2,
  hosts: { capture },
  state: () => ({
    game: false, recording: false, closed: false, active: null, retry: null,
    attempts: [], outputs: [], expected: {},
  }),
  choices(w): Choice<Act>[] {
    const s = w.state;
    if (s.closed) return [];
    if (w.step >= maxSteps - 1) return [choice<Act>({ op: "close" })];
    const actions = kinds.map((kind) => choice<Act>({ op: "request", kind }));
    actions.push(
      choice<Act>({ op: "request", kind: "concat", convert: true }),
      choice<Act>({ op: s.game ? "gameStop" : "gameStart" }, s.game ? 5 : 1),
      choice<Act>({ op: s.recording ? "recordStop" : "recordStart" }, s.recording ? 5 : 1),
    );
    if (s.active) {
      actions.push(
        choice<Act>({ op: "complete" }, 4),
        choice<Act>({ op: "cancel", kind: "shrink" }),
        choice<Act>({ op: "cancel", kind: "concat" }),
        choice<Act>({ op: "close" }),
      );
    }
    if (s.retry) actions.push(choice<Act>({ op: "retry" }, 3));
    return actions;
  },
  act(w, a) {
    const s = w.state;
    if (s.closed) return;
    let command: Command = a;
    let expected = "idle";
    switch (a.op) {
      case "request":
      case "retry": {
        const job = a.op === "retry" ? s.retry : { id: s.attempts.length, kind: a.kind, convert: a.convert };
        if (!job) return;
        if (a.op === "retry") s.retry = null;
        command = { ...a, ...job };
        s.attempts[job.id] = (s.attempts[job.id] ?? 0) + 1;
        if (s.active || (job.kind !== "trim" && (s.game || s.recording))) {
          expected = "busy";
          if (a.op === "request") s.retry = job;
        } else {
          s.active = job;
          expected = "accepted";
        }
        break;
      }
      case "gameStart":
      case "gameStop":
        if (s.game === (a.op === "gameStart")) return;
        s.game = !s.game;
        if (s.game && s.active?.kind !== "trim") expected = finish(s, true);
        break;
      case "recordStart":
      case "recordStop":
        if (s.recording === (a.op === "recordStart")) return;
        s.recording = !s.recording;
        if (s.recording && s.active?.kind !== "trim") expected = finish(s, true);
        break;
      case "close":
        s.closed = true;
        s.recording = false;
        expected = finish(s, true);
        break;
      case "cancel":
        if (s.active?.kind === a.kind) expected = finish(s, true);
        break;
      case "complete":
        expected = finish(s, false);
        break;
    }
    const sent = w.hosts.capture.send(command);
    s.expected[sent.id] = expected;
  },
  reply(w, sent, actual) {
    const expected = w.state.expected[sent.id];
    delete w.state.expected[sent.id];
    const admission = sent.action.op === "request" || sent.action.op === "retry";
    expect(actual, admission ? "clip-admission" : "clip-interruption-or-completion").toEqual(expected);
  },
  check(w) {
    const s = w.state;
    const snap = w.snapshots.capture;
    assert(snap.intact, "originals-byte-identical");
    assert(!snap.cancelled, "unrelated-cancel-preserves-active-job");
    assert(snap.running.length <= 1, "one-clip-worker");
    expect(snap.running, "active-job").toEqual(s.active ? [s.active.kind] : []);
    expect(snap.recording, "recording-state").toEqual(s.recording);
    expect(snap.staging, "only-active-job-has-staging").toEqual(s.active ? 1 : 0);
    expect(snap.outputs, "only-completed-jobs-published").toEqual([...s.outputs].sort());
    assert(snap.hasSamples, "published-mp4-has-samples");
    expect(snap.attempts, "same-input-on-retry").toEqual([...s.attempts]);
    assert(snap.attempts.every((n) => n <= 2), "at-most-one-retry");
  },
});
