import { afterAll, beforeAll, expect, test } from "bun:test";
import path from "node:path";
import { gen, property } from "@anomaly/tear/pbt";
import { propTest } from "@anomaly/tear/pbt/bun";

const here = import.meta.dir;
const project = path.join(here, "SteamTransferProbe", "SteamTransferProbe.csproj");
const dll = path.join(here, "SteamTransferProbe", "bin", "Release", "SteamTransferProbe.dll");

type Manifest = {
  manifestExists: boolean;
  stateFlags: number;
  bytesDownloaded: number | null;
  bytesToDownload: number | null;
  bytesStaged: number | null;
  bytesToStage: number | null;
  buildId: string | null;
  targetBuildId: string | null;
  updateResult: number | null;
  logPhase: number;
  logSuspended: boolean;
};

type Reading = {
  state: "None" | "Downloading" | "Staging" | "Verifying" | "Allocating" | "Paused" | "Queued" | "Error";
  done: number | null;
  total: number | null;
  percent: number | null;
  complete: boolean;
  warmState: Reading["state"];
  warmDone: number | null;
  warmTotal: number | null;
};

let child: ReturnType<typeof Bun.spawn> | null = null;
let reader: ReadableStreamDefaultReader<Uint8Array> | null = null;
let buffered = "";
const decoder = new TextDecoder();

async function nextLine(): Promise<string> {
  while (true) {
    const newline = buffered.indexOf("\n");
    if (newline >= 0) {
      const line = buffered.slice(0, newline);
      buffered = buffered.slice(newline + 1);
      return line;
    }
    reader ??= (child as ReturnType<typeof Bun.spawn>).stdout.getReader();
    const { value, done } = await reader.read();
    if (done) return "";
    buffered += decoder.decode(value, { stream: true });
  }
}

async function classify(input: Manifest): Promise<Reading> {
  if (!child) {
    child = Bun.spawn(["dotnet", dll], { stdin: "pipe", stdout: "pipe", stderr: "pipe" });
  }
  const stdin = child.stdin;
  if (!stdin || typeof stdin === "number") throw new Error("probe has no stdin");
  stdin.write(JSON.stringify(input) + "\n");
  await stdin.flush();
  const text = (await nextLine()).trim();
  if (!text) return { state: "Error", done: null, total: null, percent: null, complete: false, warmState: "Error", warmDone: null, warmTotal: null };
  return JSON.parse(text) as Reading;
}

const UPDATE_STARTED = 1024;
const UPDATE_PAUSED = 512;
const DOWNLOADING = 1048576;
const STAGING = 2097152;
const COMMITTING = 4194304;
const VALIDATING = 131072;
const PREALLOCATING = 524288;
const RECONFIGURING = 65536;
const ADDING_FILES = 262144;
const UPDATE_RUNNING = 256;
const UPDATE_STOPPING = 8388608;
const MOVING =
  UPDATE_RUNNING | DOWNLOADING | STAGING | COMMITTING | VALIDATING | PREALLOCATING |
  RECONFIGURING | ADDING_FILES | UPDATE_STOPPING;
const DOWNSTREAM = STAGING | COMMITTING | VALIDATING | PREALLOCATING;

const flags = gen.oneOf([
  gen.constantFrom(0, 1, 2, 4, 6, 10, 1026, 1030, 1538, 1038, 2054, 1049602, 2101254, 4195334, 524390),
  gen.int({ min: 0, max: 8388607 }),
]);
const smallBytes = gen.oneOf([
  gen.constantFrom(null, 0, 1, 500, 1000),
  gen.int({ min: 0, max: 2000 }),
]);

beforeAll(() => {
  if (process.platform !== "win32") return;
  const build = Bun.spawnSync(["dotnet", "build", project, "-c", "Release", "-nologo", "-v", "q"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  if (build.exitCode !== 0) {
    throw new Error(new TextDecoder().decode(build.stdout) + new TextDecoder().decode(build.stderr));
  }
}, 600_000);

afterAll(() => {
  try {
    child?.kill();
  } catch {}
});

type AppRow = { id: string; state: string; done: number | null; total: number | null };
type AppState = {
  app: string;
  readable: boolean;
  flags: number | null;
  updateResult: number | null;
  buildId: string | null;
  targetBuildId: string | null;
  downloaded: number | null;
  toDownload: number | null;
  staged: number | null;
  toStage: number | null;
  logPhase: number;
  suspended: boolean;
};
type SeqStepResult = {
  kind: string;
  rows: AppRow[];
  tick: { phase: string; percent: number | null; done: number | null; total: number | null; completed: boolean } | null;
  queueChanged: boolean;
  apps: AppState[];
};

type Sequence = {
  sequence: Array<Record<string, unknown>>;
};

async function runSequence(sequence: Array<Record<string, unknown>>): Promise<SeqStepResult[]> {
  if (!child) {
    child = Bun.spawn(["dotnet", dll], { stdin: "pipe", stdout: "pipe", stderr: "pipe" });
  }
  const stdin = child.stdin;
  if (!stdin || typeof stdin === "number") throw new Error("probe has no stdin");
  stdin.write(JSON.stringify({ sequence } satisfies Sequence) + "\n");
  await stdin.flush();
  const text = (await nextLine()).trim();
  if (!text) throw new Error("probe returned no sequence answer");
  return (JSON.parse(text) as { steps: SeqStepResult[] }).steps;
}

const DOWNLOADING_BIT = 1048576;
const STAGING_BIT = 2097152;
const COMMITTING_BIT = 4194304;
const VALIDATING_BIT = 131072;
const PREALLOCATING_BIT = 524288;
const RECONFIGURING_BIT = 65536;
const ADDING_BIT = 262144;
const RUNNING_BIT = 256;
const STOPPING_BIT = 8388608;
const MOVING_BITS =
  RUNNING_BIT | DOWNLOADING_BIT | STAGING_BIT | COMMITTING_BIT | VALIDATING_BIT | PREALLOCATING_BIT |
  RECONFIGURING_BIT | ADDING_BIT | STOPPING_BIT;
const QUEUE_BIT = 8;
const PAUSED_BIT = 512;
const STARTED_BIT = 1024;
const UNINSTALLED_BITS = 1 | 2048;
const READY_BIT = 4;

const LOG_NONE = 0;
const LOG_DOWNLOADING = 1;
const LOG_STAGING = 2;
const LOG_COMMITTING = 3;
const LOG_IDLE = 4;
const LOG_QUEUED = 5;
const LOG_RUNNING = 6;

const appGen = gen.constantFrom("3768760", "2073850");
const acfGen = gen.record({
  kind: gen.constant("acf" as const),
  app: appGen,
  flags: gen.constantFrom(0, 2, 4, 6, 8, 10, 1026, 1030, 1038, 1538, 1049602, 2101254),
  downloaded: gen.constantFrom(null, 0, 100, 500, 1000),
  toDownload: gen.constantFrom(null, 0, 1000),
  staged: gen.constantFrom(null, 0, 100, 500, 3000),
  toStage: gen.constantFrom(null, 0, 3000),
  build: gen.constantFrom(null, "1", "2"),
  target: gen.constantFrom(null, "1", "2"),
  result: gen.constantFrom(null, 0, 2, 3, 12),
});
const missingGen = gen.record({ kind: gen.constant("missing" as const), app: appGen });
const garbleGen = gen.record({ kind: gen.constant("garble" as const), app: appGen });
const logGen = gen.record({
  kind: gen.constant("log" as const),
  app: appGen,
  phase: gen.int({ min: 0, max: 10 }),
});
const ipcGen = gen.record({
  kind: gen.constant("ipc" as const),
  app: gen.constant("3768760" as const),
  downloaded: gen.constantFrom(0, 100, 400, 600, 1000),
  toDownload: gen.constant(1000),
  processed: gen.constant(0),
  toProcess: gen.constant(0),
});
const stepGen = gen.oneOf(acfGen, missingGen, garbleGen, logGen, ipcGen);
const randomSeqGen = gen.array(stepGen, { minLength: 1, maxLength: 24 });

const settledAcf = (app: string) => ({
  kind: "acf" as const,
  app,
  flags: 4,
  downloaded: 1000,
  toDownload: 1000,
  staged: 0,
  toStage: 0,
  build: "2",
  target: "2",
  result: 0,
});

const RUNNING_UPDATE = {
  kind: "acf" as const,
  app: "3768760",
  flags: 1030,
  downloaded: 500,
  toDownload: 1000,
  staged: 0,
  toStage: 0,
  build: "1",
  target: "2",
  result: 0,
};
const SETTLED_BUILD = {
  kind: "acf" as const,
  app: "3768760",
  flags: 4,
  downloaded: 1000,
  toDownload: 1000,
  staged: 0,
  toStage: 0,
  build: "2",
  target: "2",
  result: 0,
};
const IPC_ONLY_LANDING = [
  { ...RUNNING_UPDATE, flags: 6, downloaded: 0, toDownload: 0 },
  { kind: "ipc" as const, app: "3768760", downloaded: 100, toDownload: 1000, processed: 0, toProcess: 0 },
  ...Array.from({ length: 20 }, () => ({ ...SETTLED_BUILD })),
];
const ROLLBACK_BUILD = {
  kind: "acf" as const,
  app: "3768760",
  flags: 4,
  downloaded: 1000,
  toDownload: 1000,
  staged: 0,
  toStage: 0,
  build: "1",
  target: "1",
  result: 3,
};

const landingSeqGen = gen.record({ extra: gen.int({ min: 0, max: 3 }) }).map(({ extra }) => [
  { ...RUNNING_UPDATE },
  ...Array.from({ length: 20 + extra }, () => ({ ...SETTLED_BUILD })),
]);

const rollbackSeqGen = gen.record({ extra: gen.int({ min: 0, max: 3 }) }).map(({ extra }) => [
  { ...RUNNING_UPDATE },
  ...Array.from({ length: 20 + extra }, () => ({ ...ROLLBACK_BUILD })),
]);

const retrySeqGen = gen.constantFrom(100, 400, 900).map((downloaded) => [
  { ...ROLLBACK_BUILD },
  { kind: "ipc" as const, app: "3768760", downloaded, toDownload: 1000, processed: 0, toProcess: 0 },
  { kind: "ipc" as const, app: "3768760", downloaded: 1000, toDownload: 1000, processed: 0, toProcess: 0 },
  ...Array.from({ length: 20 }, () => ({ ...SETTLED_BUILD })),
]);

const readGapSeqGen = gen
  .record({
    gap: gen.constantFrom("missing", "garble"),
    first: gen.constantFrom(100, 400, 700),
    second: gen.constantFrom(600, 800, 900),
    third: gen.constantFrom(950, 999),
  })
  .map(({ gap, first, second, third }) => {
    const ipc = (downloaded: number) => ({
      kind: "ipc" as const,
      app: "3768760",
      downloaded,
      toDownload: 1000,
      processed: 0,
      toProcess: 0,
    });
    return [
      settledAcf("3768760"),
      ipc(first),
      gap === "missing"
        ? { kind: "missing" as const, app: "3768760" }
        : { kind: "garble" as const, app: "3768760" },
      settledAcf("3768760"),
      ipc(second),
      ipc(third),
    ];
  });

const seqGen = gen.frequency([
  [1, readGapSeqGen],
  [1, landingSeqGen],
  [1, gen.constant(IPC_ONLY_LANDING)],
  [1, rollbackSeqGen],
  [3, randomSeqGen],
]);

function logPhaseAfter(phase: number): number | null {
  switch (phase) {
    case 0:
      return LOG_DOWNLOADING;
    case 1:
      return LOG_STAGING;
    case 2:
      return LOG_COMMITTING;
    case 3:
      return LOG_IDLE;
    case 4:
    case 5:
    case 8:
      return LOG_QUEUED;
    case 6:
    case 7:
    case 11:
      return LOG_IDLE;
    case 10:
      return LOG_RUNNING;
    default:
      return null;
  }
}

function pendingTarget(state: AppState): boolean {
  return (
    state.targetBuildId !== null &&
    state.targetBuildId !== "0" &&
    (state.buildId === null || state.buildId !== state.targetBuildId)
  );
}

function pausedState(state: AppState): boolean {
  return (
    state.suspended ||
    state.updateResult === 2 ||
    (state.flags !== null && (state.flags & PAUSED_BIT) !== 0)
  );
}

function openWork(state: AppState): boolean {
  const downloadOpen =
    state.toDownload !== null && state.toDownload > 0 && (state.downloaded === null || state.downloaded < state.toDownload);
  const stageOpen =
    state.toStage !== null && state.toStage > 0 && (state.staged === null || state.staged < state.toStage);
  return downloadOpen || stageOpen;
}

if (process.platform === "win32") {
  propTest(
    "a Steam transfer is listed exactly while Steam is finishing it",
    { maxRuns: 80, timeout: 180000 },
    property(
      gen.record({
        manifestExists: gen.bool(),
        stateFlags: flags,
        bytesDownloaded: smallBytes,
        bytesToDownload: smallBytes,
        bytesStaged: smallBytes,
        bytesToStage: smallBytes,
        buildId: gen.constantFrom(null, "1", "2"),
        targetBuildId: gen.constantFrom(null, "1", "2"),
        updateResult: gen.constantFrom(null, 0, 2, 3, 6, 12),
        logPhase: gen.constantFrom(0, 1, 2, 3, 4, 5),
        logSuspended: gen.bool(),
      }),
      async (input, cx) => {
        const reading = await classify(input);
        cx.collect(reading.state + "/" + (reading.complete ? "finished" : "open"));

        expect(reading.state, "classifier-answered").not.toBe("Error");
        expect(reading.warmState, "cold-discovery-finds-the-same-row").toBe(reading.state);
        expect(reading.warmDone, "cold-discovery-finds-the-same-bytes").toBe(reading.done);
        expect(reading.warmTotal, "cold-discovery-finds-the-same-total").toBe(reading.total);

        const downloadOpen =
          input.bytesToDownload !== null &&
          input.bytesToDownload > 0 &&
          (input.bytesDownloaded === null || input.bytesDownloaded < input.bytesToDownload);
        const stageOpen =
          input.bytesToStage !== null &&
          input.bytesToStage > 0 &&
          (input.bytesStaged === null || input.bytesStaged < input.bytesToStage);
        const moving = (input.stateFlags & MOVING) !== 0;
        const started = (input.stateFlags & UPDATE_STARTED) !== 0;
        const paused = (input.stateFlags & UPDATE_PAUSED) !== 0 || input.updateResult === 2 || input.logSuspended;
        const beingRemoved = (input.stateFlags & (1 | 2048)) !== 0;
        const logMoving = input.logPhase === 1 || input.logPhase === 2 || input.logPhase === 3;
        const pendingBuild =
          input.targetBuildId !== null &&
          input.targetBuildId !== "0" &&
          (input.buildId === null || input.buildId !== input.targetBuildId);

        if (reading.complete) {
          expect(reading.state, "nothing-finished-is-listed").toBe("None");
        }
        if (reading.state !== "None") {
          expect(
            downloadOpen || stageOpen || started || moving || pendingBuild || logMoving,
            "a-listed-transfer-has-work",
          ).toBe(true);
          if (reading.done !== null && reading.total !== null) {
            expect(reading.done, "bytes-stay-inside-the-job").toBeGreaterThanOrEqual(0);
            expect(reading.done, "bytes-stay-inside-the-job").toBeLessThanOrEqual(reading.total);
          }
        }
        const terminalError = input.updateResult !== null && input.updateResult !== 0 && input.updateResult !== 2;
        if (
          input.manifestExists &&
          !reading.complete &&
          !paused &&
          !beingRemoved &&
          !(terminalError && !moving) &&
          (started || moving) &&
          (downloadOpen || stageOpen || (input.stateFlags & DOWNSTREAM) !== 0)
        ) {
          expect(reading.state, "whatever-steam-is-doing-exo-lists").not.toBe("None");
        }
        if (
          input.manifestExists &&
          !reading.complete &&
          !beingRemoved &&
          !(terminalError && !moving) &&
          paused &&
          (started || moving) &&
          (downloadOpen || stageOpen)
        ) {
          expect(reading.state, "a-paused-or-queued-transfer-is-listed").not.toBe("None");
        }
        if (reading.state === "Verifying" || reading.state === "Allocating") {
          expect(reading.done, "preparation-does-not-reuse-downloaded-bytes").toBeNull();
          expect(reading.total, "preparation-has-no-byte-count").toBeNull();
          expect(reading.percent, "preparation-has-no-percentage").toBeNull();
        }
        if (input.manifestExists && !beingRemoved && !paused && input.logPhase === 0) {
          if ((input.stateFlags & VALIDATING) !== 0) {
            expect(reading.state, "a-validation-is-listed-as-verifying").toBe("Verifying");
          } else if ((input.stateFlags & PREALLOCATING) !== 0) {
            expect(reading.state, "preallocation-is-listed-as-allocating").toBe("Allocating");
          }
        }
        if (reading.state === "Staging" && stageOpen) {
          expect(reading.done, "staging-reports-staged-bytes").toBe(input.bytesStaged);
          expect(reading.total, "staging-reports-the-stage-total").toBe(input.bytesToStage);
        }
        if (reading.state === "Downloading" && downloadOpen && input.bytesDownloaded !== null) {
          expect(reading.done, "downloading-reports-downloaded-bytes").toBe(input.bytesDownloaded);
          expect(reading.total, "downloading-reports-the-download-total").toBe(input.bytesToDownload);
        }
      },
    ).example([{
      manifestExists: true, stateFlags: 524390,
      bytesDownloaded: null, bytesToDownload: null, bytesStaged: null, bytesToStage: null,
      buildId: null, targetBuildId: null, updateResult: null, logPhase: 0, logSuspended: false,
    }]).example([{
      manifestExists: true, stateFlags: VALIDATING | 4,
      bytesDownloaded: 1000, bytesToDownload: 1000, bytesStaged: 500, bytesToStage: 1000,
      buildId: "1", targetBuildId: "2", updateResult: 0, logPhase: 0, logSuspended: false,
    }]),
  );

  propTest(
    "an unchanged cancellation from before the retry never stops the new build",
    { maxRuns: 10, timeout: 60000 },
    property(retrySeqGen, async (steps) => {
      const results = await runSequence(steps);
      for (const result of results) {
        expect(result.tick?.phase, "the retry never reuses the previous cancellation").not.toBe("cancelled");
      }
      expect(results.at(-1)?.tick?.completed, "the retry finishes after the new build lands").toBe(true);
    }),
  );

  propTest(
    "a Steam drawer row follows the newest evidence over a sequence of ticks",
    { maxRuns: 60, timeout: 300000 },
    property(seqGen, async (steps, cx) => {
      const results = await runSequence(steps);
      expect(results.length, "every-step-answered").toBe(steps.length);

      const oracle = new SequenceOracle();
      for (let i = 0; i < results.length; i++) {
        const step = steps[i];
        const result = results[i];
        cx.collect(result.kind);
        expect(result.kind, "step-kind").toBe(step.kind);
        oracle.expectStep(step, result);
      }
    }),
  );
}

const UPDATE_REQUIRED_BIT = 2;
const FILES_BAD_BITS = 32 | 128;
const UNINSTALLING_BIT = 2048;
const BACKUP_BIT = 4096;
const BUSY_BITS =
  MOVING_BITS | STARTED_BIT | UNINSTALLING_BIT | BACKUP_BIT;
const DEFAULT_STAMP = "2026-12-10 13:00:00";

const QUEUED_UPDATE = {
  kind: "acf" as const,
  flags: 10,
  downloaded: 0,
  toDownload: 1000,
  staged: 0,
  toStage: 1000,
  build: "1",
  target: "2",
  result: 0,
};
const AVAILABLE_UPDATE = {
  kind: "acf" as const,
  flags: 6,
  downloaded: 0,
  toDownload: 1000,
  staged: 0,
  toStage: 1000,
  build: "1",
  target: "2",
  result: 0,
};
const FINISHED_BUILD = {
  kind: "acf" as const,
  flags: 4,
  downloaded: 1000,
  toDownload: 1000,
  staged: 0,
  toStage: 0,
  build: "3",
  target: "3",
  result: 0,
};
const STOPPED_WITH_DISK_ERROR = {
  kind: "acf" as const,
  flags: 6,
  downloaded: 1000,
  toDownload: 1000,
  staged: 100,
  toStage: 1000,
  build: "1",
  target: "2",
  result: 12,
  writtenAt: "2026-12-10 12:00:00",
};

function readyManifest(state: AppState): boolean {
  if (!state.readable || state.flags === null) return false;
  const flags = state.flags;
  if ((flags & READY_BIT) === 0) return false;
  if ((flags & (BUSY_BITS | PAUSED_BIT)) !== 0) return false;
  if ((flags & (UPDATE_REQUIRED_BIT | FILES_BAD_BITS)) !== 0) return false;
  if (openWork(state) || pendingTarget(state)) return false;
  return true;
}

function manifestSignature(state: AppState): string {
  return JSON.stringify([
    state.buildId, state.targetBuildId, state.updateResult,
    state.downloaded, state.toDownload, state.staged, state.toStage,
  ]);
}

function stampOf(step: Record<string, unknown>): string {
  return typeof step.writtenAt === "string" ? step.writtenAt : "2026-12-10 14:00:00";
}

function newestEvent(step: Record<string, unknown>): string {
  return typeof step.at === "string" ? step.at : DEFAULT_STAMP;
}

function stateOfStep(step: Record<string, unknown>): AppState | null {
  if (String(step.kind) !== "acf") return null;
  const flags = typeof step.flags === "number" ? step.flags : null;
  if (flags === null) return null;
  const str = (v: unknown) => (typeof v === "string" ? v : null);
  const num = (v: unknown) => (typeof v === "number" ? v : null);
  return {
    app: step.app === undefined ? "3768760" : String(step.app),
    readable: true,
    flags,
    updateResult: num(step.result),
    buildId: str(step.build),
    targetBuildId: str(step.target),
    downloaded: num(step.downloaded),
    toDownload: num(step.toDownload),
    staged: num(step.staged),
    toStage: num(step.toStage),
    logPhase: 0,
    suspended: false,
  };
}

function buildLanded(state: AppState, target: string | null): boolean {
  if (target === null) return true;
  const build = state.buildId?.trim() ?? null;
  if (build === null) return false;
  return /^\d+$/.test(build) && /^\d+$/.test(target)
    ? Number(build) >= Number(target)
    : build === target;
}

function blockedByTerminal(state: AppState): boolean {
  return state.updateResult !== null && state.updateResult !== 0 && state.updateResult !== 2;
}

function busyState(state: AppState): boolean {
  if (!state.readable) return false;
  if (openWork(state)) return true;
  return state.flags !== null && (state.flags & BUSY_BITS) !== 0;
}

function ipcOpenAt(step: Record<string, unknown>): boolean {
  if (String(step.kind) !== "ipc") return false;
  const downloaded = typeof step.downloaded === "number" ? step.downloaded : null;
  const toDownload = typeof step.toDownload === "number" ? step.toDownload : null;
  return toDownload !== null && toDownload > 0 && (downloaded === null || downloaded < toDownload);
}

class SequenceOracle {
  private previous: SeqStepResult | null = null;
  private newestLog = new Map<string, number>();
  private newestLogAt = new Map<string, string>();
  private manifestAt = new Map<string, string>();
  private present = new Set<string>();
  private misses = new Map<string, number>();
  private current = new Map<string, AppState | null>();
  private baseline = new Map<string, string>();
  private target = new Map<string, string>();
  private sawNotReady = new Map<string, boolean>();
  private sawWork = new Map<string, boolean>();
  private landed = new Map<string, AppState>();
  private readyStreak = 0;
  private ipc: Record<string, unknown> | null = null;

  expectStep(step: Record<string, unknown>, result: SeqStepResult): void {
    const kind = String(step.kind);
    const app = step.app === undefined ? "3768760" : String(step.app);
    const id = "steam:" + app;

    if (kind === "acf") {
      this.manifestAt.set(app, stampOf(step));
      this.present.add(app);
      const state = stateOfStep(step);
      this.current.set(app, state);
      if (state !== null) {
        const signature = manifestSignature(state);
        if (!this.baseline.has(app)) this.baseline.set(app, signature);
        if (!readyManifest(state)) this.sawNotReady.set(app, true);
        if (busyState(state)) this.sawWork.set(app, true);
        if (pendingTarget(state) && state.targetBuildId !== null) {
          this.target.set(app, state.targetBuildId);
        }
      }
    }
    if (kind === "missing" || kind === "dark" || kind === "garble") this.current.set(app, null);
    if (kind === "missing" || kind === "dark") this.present.delete(app);
    if (kind === "garble") this.present.add(app);
    if (kind === "dark") this.ipc = null;
    if (kind === "ipc") this.ipc = step;

    const ids = new Set([...(this.previous?.rows ?? []).map((row) => row.id), id]);
    for (const rowId of ids) {
      const rowApp = rowId.slice("steam:".length);
      if (this.present.has(rowApp)) this.misses.delete(rowId);
      else this.misses.set(rowId, (this.misses.get(rowId) ?? 0) + 1);
    }
    if (kind === "log" && logPhaseAfter(Number(step.phase)) !== null) {
      this.newestLog.set(app, Number(step.phase));
      this.newestLogAt.set(app, newestEvent(step));
    }

    for (const input of this.current.values()) {
      if (input === null) continue;
      const logEvent = this.newestLog.get(input.app);
      const state = {
        ...input,
        logPhase: logEvent === undefined ? LOG_NONE : logPhaseAfter(logEvent) ?? LOG_NONE,
        suspended: logEvent === 5,
      };
      const rowId = "steam:" + state.app;
      const row = result.rows.find((candidate) => candidate.id === rowId);
      if (kind === "lock" && state.app === app) continue;
      const moving = state.flags !== null && (state.flags & MOVING_BITS) !== 0;
      const terminal = state.updateResult !== null && state.updateResult !== 0 && state.updateResult !== 2;
      const logAt = this.newestLogAt.get(state.app);
      const retryAfterStop =
        logAt !== undefined &&
        this.manifestAt.get(state.app) !== undefined &&
        logAt > this.manifestAt.get(state.app)! &&
        [LOG_DOWNLOADING, LOG_STAGING, LOG_RUNNING].includes(state.logPhase);

      if (terminal && !moving && !retryAfterStop) {
        expect(row, "a-terminal-result-removes-the-row").toBeUndefined();
      }

      if (row?.state === "installing" && state.toStage !== null && state.toStage > 0) {
        if (state.staged !== null) {
          expect(row.done, "a-staging-row-shows-the-newest-staged-bytes").toBe(state.staged);
        }
        expect(row.total, "a-staging-row-shows-the-stage-total").toBe(state.toStage);
      }
      if (row?.state === "downloading" && state.toDownload !== null && state.toDownload > 0) {
        if (state.downloaded !== null) {
          expect(row.done, "a-downloading-row-shows-the-newest-downloaded-bytes").toBe(state.downloaded);
        }
        expect(row.total, "a-downloading-row-shows-the-download-total").toBe(state.toDownload);
      }

      if (row?.state === "queued") {
        const logQueued = state.logPhase === LOG_QUEUED;
        const queuedBit = state.flags !== null && (state.flags & QUEUE_BIT) !== 0;
        const startedNoBytes =
          state.flags !== null &&
          (state.flags & STARTED_BIT) !== 0 &&
          (pendingTarget(state) || (state.downloaded ?? 0) === 0);
        expect(
          logQueued || queuedBit || startedNoBytes,
          "a-queued-row-has-current-queue-evidence-not-an-old-line " +
            JSON.stringify({ state, row, newest: this.newestLog.get(state.app) }),
        ).toBe(true);
      }
      if (
        state.flags !== null &&
        (state.flags & UNINSTALLED_BITS) === 0 &&
        (state.flags & PAUSED_BIT) === 0 &&
        !state.suspended &&
        state.updateResult !== 2 &&
        !terminal &&
        (state.flags & QUEUE_BIT) !== 0 &&
        !moving &&
        state.logPhase !== LOG_DOWNLOADING &&
        state.logPhase !== LOG_STAGING &&
        state.logPhase !== LOG_COMMITTING &&
        (openWork(state) || pendingTarget(state))
      ) {
        expect(row?.state, "the-manifest-queue-bit-keeps-the-row-waiting").toBe("queued");
      }

      const observedLog = result.apps.find((observed) => observed.app === state.app)?.logPhase;
      expect(observedLog, "the-newest-log-event-decides-the-phase").toBe(state.logPhase);
    }

    if (result.tick !== null) {
      const tick = result.tick;
      const primary = this.current.get(APP) ?? null;
      const target = this.target.get(APP) ?? null;
      const signature = primary === null ? null : manifestSignature(primary);
      const baseline = this.baseline.get(APP) ?? null;
      const fresh = this.sawNotReady.get(APP) === true || (signature !== null && signature !== baseline);
      const ipcOpen = this.ipc !== null && ipcOpenAt(this.ipc);
      if (ipcOpen) this.sawWork.set(APP, true);
      if (primary !== null && fresh && readyManifest(primary) && buildLanded(primary, target) &&
          (primary.updateResult === null || primary.updateResult === 0)) {
        this.landed.set(APP, primary);
      }
      const newestLanding = this.landed.get(APP);
      const confirmedLanding = primary !== null && newestLanding === primary && buildLanded(newestLanding, target);
      const ready = confirmedLanding && this.sawWork.get(APP) === true;
      if (ready) this.readyStreak++;
      else if (primary !== null || this.ipc !== null) this.readyStreak = 0;

      if (tick.completed) {
        expect(confirmedLanding, "completion-needs-a-confirmed-new-build").toBe(true);
        expect(this.readyStreak, "completion-needs-twenty-ready-ticks").toBeGreaterThanOrEqual(20);
      }
      if (tick.phase === "finalizing") {
        expect(
          confirmedLanding,
          "finalizing-needs-a-confirmed-landing " + JSON.stringify({ primary, tick }),
        ).toBe(true);
      }
      if (ready && this.readyStreak >= 20) {
        expect(tick.completed, "a-settled-build-completes-after-twenty-ready-ticks").toBe(true);
      }
      if (
        primary?.readable &&
        primary.flags !== null &&
        (primary.flags & READY_BIT) !== 0 &&
        (primary.flags & MOVING_BITS) === 0 &&
        pendingTarget(primary) &&
        primary.toDownload !== null &&
        primary.toDownload > 0 &&
        (primary.downloaded ?? 0) < primary.toDownload
      ) {
        expect(result.tick.completed, "a-pending-target-build-never-completes-on-a-live-client").toBe(false);
        expect(result.tick.phase, "a-pending-target-build-keeps-the-clients-progress").not.toBe("finalizing");
      }
      const ipcStep = step as { downloaded?: number; toDownload?: number };
      if (
        !fresh &&
        primary !== null &&
        readyManifest(primary) &&
        !pausedState(primary) &&
        kind === "ipc" && ipcOpen
      ) {
        expect(result.tick.completed, "an-unchanged-manifest-cannot-confirm-completion-over-live-progress").toBe(
          false,
        );
        expect(result.tick.phase, "an-unchanged-manifest-is-not-finalizing").not.toBe("finalizing");
        expect(
          ["downloading", "installing"],
          "an-unchanged-manifest-keeps-the-clients-progress " + JSON.stringify({ primary, tick: result.tick }),
        ).toContain(result.tick.phase);
        expect(result.tick.total, "the-drawer-shows-the-clients-total").toBe(ipcStep.toDownload);
        if (result.tick.phase === "downloading") {
          expect(result.tick.done, "the-drawer-shows-the-newest-downloaded-bytes").toBe(ipcStep.downloaded);
        }
      }
    }

    if (["missing", "dark", "lock", "garble", "ipc"].includes(kind)) {
      const expected = (this.previous?.rows ?? []).filter((row) => (this.misses.get(row.id) ?? 0) < 3);
      expect(
        result.rows,
        "a-row-survives-until-three-scans-agree-it-is-gone " +
          JSON.stringify({ kind, misses: Object.fromEntries(this.misses), step }),
      ).toEqual(expected);
    }

    if (this.previous) {
      const before = new Map(this.previous.rows.map((row) => [row.id, row]));
      const after = new Map(result.rows.map((row) => [row.id, row]));
      const ids = new Set([...before.keys(), ...after.keys()]);
      let visible = false;
      for (const visibleId of ids) {
        const a = before.get(visibleId);
        const b = after.get(visibleId);
        if (!a || !b || a.state !== b.state || a.done !== b.done || a.total !== b.total) visible = true;
      }
      if (visible) {
        expect(result.queueChanged, "a-drawer-visible-change-is-delivered").toBe(true);
      }
    }

    this.previous = result;
  }
}

function rowOf(result: SeqStepResult, id: string): AppRow | undefined {
  return result.rows.find((row) => row.id === id);
}

const APP = "3768760";
const OTHER = "2073850";

const fixedTest = process.platform === "win32" ? test : test.skip;

fixedTest("a live client download outranks a stale queue bit", async () => {
  const steps = [
    {
      kind: "acf" as const,
      app: APP,
      flags: 1038,
      downloaded: null,
      toDownload: null,
      staged: null,
      toStage: null,
      build: null,
      target: null,
      result: null,
    },
    { kind: "ipc" as const, app: APP, downloaded: 100, toDownload: 1000, processed: 0, toProcess: 0 },
    { kind: "ipc" as const, app: APP, downloaded: 0, toDownload: 1000, processed: 0, toProcess: 0 },
  ];
  const results = await runSequence(steps);

  for (const tick of [results[1].tick, results[2].tick]) {
    expect(tick?.phase, "the-clients-download-is-the-listed-phase").toBe("downloading");
    expect(tick?.total, "the-clients-total-is-shown").toBe(1000);
    expect(tick?.completed, "a-live-download-never-completes").toBe(false);
  }
  expect(results[1].tick?.done, "the-clients-downloaded-bytes-are-shown").toBe(100);
  expect(results[2].tick?.done, "zero-bytes-are-still-a-download").toBe(0);
});

fixedTest("a locked manifest scan keeps a queued row", async () => {
  const steps = [
    { ...RUNNING_UPDATE, app: APP },
    { ...QUEUED_UPDATE, app: OTHER },
    { kind: "lock" as const, app: OTHER },
    { kind: "lock" as const, app: OTHER },
    { kind: "lock" as const, app: OTHER },
    { kind: "lock" as const, app: OTHER },
  ];
  const results = await runSequence(steps);

  expect(rowOf(results[1], "steam:" + OTHER)?.state, "the-queued-row-is-listed").toBe("queued");
  expect(rowOf(results[1], "steam:" + APP)?.state, "the-running-row-is-listed").toBe("downloading");
  for (let i = 2; i < results.length; i++) {
    expect(results[i].rows, "a-locked-manifest-scan-changes-no-row " + i).toEqual(results[1].rows);
    expect(rowOf(results[i], "steam:" + OTHER)?.state, "the-queued-row-survives-the-lock " + i).toBe("queued");
  }
});

fixedTest("twenty dark ticks never complete the build Steam never confirmed", async () => {
  const ipc = (downloaded: number) => ({
    kind: "ipc" as const,
    app: APP,
    downloaded,
    toDownload: 1000,
    processed: 0,
    toProcess: 0,
  });
  const steps: Array<Record<string, unknown>> = [
    { ...SETTLED_BUILD, app: APP },
    ipc(400),
    ...Array.from({ length: 20 }, () => ({ kind: "dark" as const, app: APP })),
    { ...SETTLED_BUILD, app: APP },
    ipc(600),
    ...Array.from({ length: 20 }, () => ({ ...FINISHED_BUILD, app: APP })),
  ];
  const results = await runSequence(steps);

  const oracle = new SequenceOracle();
  for (let i = 0; i < steps.length; i++) oracle.expectStep(steps[i], results[i]);
  for (let i = 2; i <= 21; i++) {
    expect(results[i].tick?.completed, "no-completion-during-the-dark-ticks " + i).toBe(false);
    expect(results[i].tick?.phase, "the-dark-tick-is-not-finalizing " + i).not.toBe("finalizing");
  }
  expect(results[22].tick?.completed, "no-completion-on-the-same-old-build").toBe(false);
  expect(results[23].tick?.phase, "the-restored-client-progress-is-delivered").toBe("downloading");
  expect(results[23].tick?.done, "the-restored-client-bytes-are-delivered").toBe(600);
  expect(results[23].tick?.total, "the-restored-client-total-is-delivered").toBe(1000);
  expect(results[results.length - 1].tick?.completed, "the-confirmed-build-completes").toBe(true);
});

fixedTest("a newer staging event revives a disk-space-stopped transfer and an older one does not", async () => {
  const steps = [
    { ...STOPPED_WITH_DISK_ERROR, app: APP },
    { kind: "log" as const, app: APP, phase: 3, at: "2026-12-10 12:10:00" },
    { kind: "log" as const, app: APP, phase: 1, at: "2026-12-10 11:00:00" },
    { kind: "log" as const, app: APP, phase: 1, at: "2026-12-10 12:30:00" },
  ];
  const results = await runSequence(steps);

  expect(results[1].rows, "the-stopped-transfer-is-not-listed").toEqual([]);
  expect(results[2].rows, "an-older-staging-line-never-revives-it").toEqual([]);
  const retried = rowOf(results[3], "steam:" + APP);
  expect(retried?.state, "the-newer-staging-line-revives-it").toBe("installing");
});

fixedTest("a scheduler removal takes an available update out of the drawer", async () => {
  const steps = [
    { ...RUNNING_UPDATE, app: APP },
    { ...QUEUED_UPDATE, app: OTHER },
    { kind: "log" as const, app: OTHER, phase: 4 },
    { ...AVAILABLE_UPDATE, app: OTHER },
    { kind: "log" as const, app: OTHER, phase: 8 },
    { kind: "log" as const, app: OTHER, phase: 11 },
  ];
  const results = await runSequence(steps);

  expect(rowOf(results[2], "steam:" + OTHER)?.state, "the-queued-row-is-listed").toBe("queued");
  expect(rowOf(results[4], "steam:" + OTHER)?.state, "staying-in-schedule-keeps-it-waiting").toBe("queued");
  expect(rowOf(results[5], "steam:" + OTHER), "removed-from-schedule-leaves-the-drawer").toBeUndefined();
  expect(rowOf(results[5], "steam:" + APP)?.state, "the-running-update-stays").toBe("downloading");
  const available = results[5].apps.find((state) => state.app === OTHER);
  expect(available?.flags, "the-available-manifest-still-has-a-target").toBe(AVAILABLE_UPDATE.flags);
  expect(available !== undefined && pendingTarget(available), "the-available-manifest-still-has-a-pending-target").toBe(true);
});

fixedTest("a settled new build finalizes over a later client tick and the oracle accepts it", async () => {
  const steps: Array<Record<string, unknown>> = [
    { ...RUNNING_UPDATE },
    { ...SETTLED_BUILD },
    { kind: "ipc" as const, app: APP, downloaded: 0, toDownload: 1000, processed: 0, toProcess: 0 },
  ];
  const results = await runSequence(steps);
  const oracle = new SequenceOracle();
  for (let i = 0; i < steps.length; i++) oracle.expectStep(steps[i], results[i]);

  expect(results[1].tick?.completed, "a settled build is not complete on its first tick").toBe(false);
  expect(results[1].tick?.phase, "the settled build finalizes").toBe("finalizing");
  expect(results[2].tick?.phase, "the landed build stays finalizing over a stale client tick").toBe("finalizing");
  expect(results[2].tick?.completed, "one finalizing tick is not completion").toBe(false);
});

fixedTest("the oracle follows a twenty-tick landing", async () => {
  const steps: Array<Record<string, unknown>> = [
    { ...RUNNING_UPDATE },
    ...Array.from({ length: 20 }, () => ({ ...SETTLED_BUILD })),
  ];
  const results = await runSequence(steps);
  const oracle = new SequenceOracle();
  for (let i = 0; i < steps.length; i++) oracle.expectStep(steps[i], results[i]);
  expect(results[results.length - 1].tick?.completed, "the twentieth ready tick completes").toBe(true);
});

fixedTest("IPC alone starts the pending build that completes on the twentieth settled tick", async () => {
  const results = await runSequence(IPC_ONLY_LANDING);
  const oracle = new SequenceOracle();
  for (let i = 0; i < IPC_ONLY_LANDING.length; i++) oracle.expectStep(IPC_ONLY_LANDING[i], results[i]);
  expect(results[20].tick?.completed, "nineteen settled ticks are not completion").toBe(false);
  expect(results[21].tick?.completed, "the twentieth settled tick completes").toBe(true);
  if (process.env.EXO_STEAM_DRAWER_TEST === "1") {
    console.error("steam-drawer-ticks: " + JSON.stringify(results.map(({ tick }) => tick)));
  }
});

fixedTest("the oracle follows a cancelled rollback without reporting completion", async () => {
  const steps: Array<Record<string, unknown>> = [
    { ...RUNNING_UPDATE },
    ...Array.from({ length: 20 }, () => ({ ...ROLLBACK_BUILD })),
  ];
  const results = await runSequence(steps);
  const oracle = new SequenceOracle();
  for (let i = 0; i < steps.length; i++) oracle.expectStep(steps[i], results[i]);
  for (const result of results.slice(1)) {
    expect(result.tick?.completed, "a rolled-back build never completes").toBe(false);
    expect(result.tick?.phase, "a rolled-back build reports cancellation").toBe("cancelled");
  }
  expect(results[1].rows, "the rolled-back transfer leaves the drawer").toEqual([]);
});
