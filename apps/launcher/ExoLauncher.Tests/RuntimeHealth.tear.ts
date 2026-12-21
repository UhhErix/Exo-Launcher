import { BridgeWorker } from "../tools/tear-bridge";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { assert, choice, expect, host, test, type Choice } from "@anomaly/tear/mbt";
import { parseReport } from "../cloud/reports/src/validate.js";

type Act =
  | { op: "bootstrap" }
  | { op: "probe"; hold: boolean }
  | { op: "heartbeat"; dt: number; frames: number; visible: boolean; resting: boolean }
  | { op: "ack"; mode: "valid" | "forged" | "splash" }
  | { op: "disconnect" }
  | { op: "exitReport" }
  | { op: "flushDuringDiagnostics" };

interface BridgeReply {
  ok: boolean;
  token?: string | null;
}

interface Reply {
  ok: boolean;
  hasToken?: boolean;
}

interface BridgeSnap {
  receipts: number;
  ledger: number;
  hang: boolean;
  hangFrames: number;
  reports: string[];
}

interface Snap {
  receipts: number;
  ledger: number;
  hang: boolean;
  hangFrames: number;
  reportCount: number;
  invalidReportReasons: string[];
}

interface State {
  bootstrappedAt: number | null;
  frames: number;
  token: string | null;
  interactiveAfterBoot: boolean;
  validAckSucceeded: boolean;
  stuckSecondsAtCurrentFrame: number;
  hangExpectedNow: boolean;
  hangReportedForFrame: number | null;
}

const here = path.dirname(fileURLToPath(import.meta.url));
const debugExe = path.join(here, "bin", "x64", "Debug", "net11.0-windows10.0.26100.0", "win-x64", "ExoLauncher.Tests.exe");
const releaseExe = path.join(here, "bin", "x64", "Release", "net11.0-windows10.0.26100.0", "win-x64", "ExoLauncher.Tests.exe");
const exe = existsSync(debugExe) ? debugExe : releaseExe;
const sharedWorker = new BridgeWorker(exe, "ExoLauncher.Tests.TearModelBridge");

interface Handle {
  frames: number;
  bootstrappedAt: number | null;
  token: string | null;
}

const runtimeHost = host<Handle, Act, Reply, Snap>({
  open: async (ctx) => {
    await sharedWorker.request({ cmd: "open", bug: ctx.bug ?? null });
    return { frames: 0, bootstrappedAt: null, token: null };
  },
  act: async (h, a) => {
    if (a.op === "bootstrap") {
      const res = await sharedWorker.request<BridgeReply>({ cmd: "act", op: "bootstrap" });
      if (res.ok) {
        h.bootstrappedAt = h.frames;
        h.token = null;
      }
      return { ok: res.ok };
    }
    if (a.op === "probe") {
      const res = await sharedWorker.request<BridgeReply>({ cmd: "act", op: "probe", hold: a.hold });
      const delivered = !a.hold && Boolean(res.token);
      if (delivered && res.token) {
        h.token = res.token;
      }
      return { ok: res.ok, hasToken: delivered };
    }
    if (a.op === "heartbeat") {
      h.frames = a.frames;
      const res = await sharedWorker.request<BridgeReply>({
        cmd: "act",
        op: "heartbeat",
        dt: a.dt,
        frames: a.frames,
        visible: a.visible,
        resting: a.resting,
      });
      return { ok: res.ok };
    }
    if (a.op === "ack") {
      const booted = h.bootstrappedAt ?? 0;
      const token = a.mode === "forged" ? "forged-token-0000" : h.token;
      const frames = a.mode === "splash" ? booted : h.frames;
      const res = await sharedWorker.request<BridgeReply>({
        cmd: "act",
        op: "ack",
        token,
        frames,
        bootstrappedFrames: booted,
      });
      return { ok: res.ok };
    }
    if (a.op === "disconnect") {
      h.token = null;
      h.bootstrappedAt = null;
      const res = await sharedWorker.request<BridgeReply>({ cmd: "act", op: "disconnect" });
      return { ok: res.ok };
    }
    const res = await sharedWorker.request<BridgeReply>({ cmd: "act", op: a.op });
    return { ok: res.ok };
  },
  observe: async () => {
    const raw = await sharedWorker.request<BridgeSnap>({ cmd: "observe" });
    const invalidReportReasons: string[] = [];
    for (const body of raw.reports) {
      try {
        parseReport(JSON.parse(body));
      } catch (err) {
        invalidReportReasons.push(err instanceof Error ? err.message : String(err));
      }
    }
    return {
      receipts: raw.receipts,
      ledger: raw.ledger,
      hang: raw.hang,
      hangFrames: raw.hangFrames,
      reportCount: raw.reports.length,
      invalidReportReasons,
    };
  },
  close: async () => {
    await sharedWorker.request({ cmd: "close" });
  },
});

export default test<Act, State, { runtime: typeof runtimeHost }>({
  id: "exo-runtime-health-and-reporting",
  bug: "host-self-certifies",
  maxSteps: 12,
  hosts: { runtime: runtimeHost },
  state: () => ({
    bootstrappedAt: null,
    frames: 0,
    token: null,
    interactiveAfterBoot: false,
    validAckSucceeded: false,
    stuckSecondsAtCurrentFrame: 0,
    hangExpectedNow: false,
    hangReportedForFrame: null,
  }),
  choices(w): Choice<Act>[] {
    const s = w.state;
    return [
      choice<Act>({ op: "bootstrap" }, 2),
      choice<Act>({ op: "probe", hold: true }, 2),
      choice<Act>({ op: "probe", hold: false }, 2),
      choice<Act>({ op: "heartbeat", dt: 35, frames: s.frames, visible: true, resting: false }, 2),
      choice<Act>({ op: "heartbeat", dt: 40, frames: s.frames, visible: true, resting: true }, 2),
      choice<Act>({ op: "heartbeat", dt: 5, frames: s.frames + 1, visible: true, resting: false }, 2),
      choice<Act>({ op: "ack", mode: "valid" }, 2),
      choice<Act>({ op: "ack", mode: "forged" }, 1),
      choice<Act>({ op: "ack", mode: "splash" }, 1),
      choice<Act>({ op: "disconnect" }, 1),
      choice<Act>({ op: "exitReport" }, 1),
      choice<Act>({ op: "flushDuringDiagnostics" }, 1),
    ];
  },
  act(w, a) {
    const s = w.state;
    s.hangExpectedNow = false;
    if (a.op === "heartbeat") {
      if (a.frames > s.frames) {
        s.frames = a.frames;
        s.stuckSecondsAtCurrentFrame = 0;
        s.hangReportedForFrame = null;
        if (s.bootstrappedAt !== null && s.frames > s.bootstrappedAt) {
          s.interactiveAfterBoot = true;
        }
      } else if (a.resting && s.frames > 0) {
        s.stuckSecondsAtCurrentFrame = 0;
        s.hangReportedForFrame = null;
      } else {
        s.stuckSecondsAtCurrentFrame += a.dt;
      }
      if (s.stuckSecondsAtCurrentFrame >= 90 && s.hangReportedForFrame !== s.frames) {
        s.hangExpectedNow = true;
        s.hangReportedForFrame = s.frames;
      }
    } else if (a.op === "disconnect") {
      s.bootstrappedAt = null;
      s.token = null;
      s.interactiveAfterBoot = false;
    }
    w.hosts.runtime.send(a);
  },
  reply(w, sent, rawReply) {
    const r = rawReply as Reply;
    const s = w.state;
    const a = sent.action;
    if (a.op === "bootstrap" && r.ok) {
      s.bootstrappedAt = s.frames;
      s.token = null;
      s.interactiveAfterBoot = false;
    } else if (a.op === "probe" && !a.hold && r.hasToken) {
      s.token = "present";
    } else if (a.op === "flushDuringDiagnostics") {
      assert(r.ok, "dequeued-report-is-durable-at-shutdown-deadline");
    } else if (a.op === "ack") {
      if (a.mode === "forged" || a.mode === "splash") {
        assert(!r.ok, "invalid-ack-rejected", `mode=${a.mode} must never certify startup health`);
      } else if (r.ok) {
        assert(
          s.bootstrappedAt !== null && s.token !== null && s.interactiveAfterBoot,
          "certified-only-after-all-three-client-gates",
          "shell.startupHealthy certified before bootstrap, probe reply, and post-bootstrap interactive frame"
        );
        s.validAckSucceeded = true;
      }
    }
  },
  check(w) {
    const snap = w.snapshots.runtime;
    const s = w.state;
    if (!s.validAckSucceeded) {
      expect(snap.receipts, "no-receipt-without-ui-ack").toEqual(0);
      expect(snap.ledger, "no-ledger-without-ui-ack").toEqual(0);
    } else {
      expect(snap.receipts, "single-receipt").toEqual(1);
      expect(snap.ledger, "single-ledger-increment").toEqual(1);
    }
    expect(snap.hang, "hang-matches-visible-stall-budget").toEqual(s.hangExpectedNow);
    expect(snap.invalidReportReasons, "every-report-passes-validate-js").toEqual([]);
  },
});
