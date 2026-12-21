import { spawn, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import net from "node:net";

export class BridgeWorker {
  constructor(private exe: string, private testClass: string) {}
  private socket: net.Socket | null = null;
  private proc: ChildProcess | null = null;
  private buffer = "";
  private waiters: Array<{ resolve(line: string): void; reject(err: Error): void }> = [];

  async ensureStarted(): Promise<void> {
    if (this.socket) return;
    const exe = this.exe;
    if (!existsSync(exe)) throw new Error(`Build the test bridge first (${exe})`);

    const server = net.createServer();
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()));
    const addr = server.address() as net.AddressInfo;

    const accepted = new Promise<net.Socket>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("Timed out waiting for C# TearModelBridge connection")), 15000);
      server.once("connection", (sock) => {
        clearTimeout(timer);
        resolve(sock);
      });
    });

    this.proc = spawn(exe, ["-noLogo", "-class", this.testClass], {
      env: { ...process.env, EXO_TEAR_PORT: String(addr.port) },
      stdio: "ignore",
    });
    this.proc.unref();

    const sock = await accepted.finally(() => server.close());
    sock.setNoDelay(true);
    sock.setEncoding("utf8");
    sock.unref();
    sock.on("data", (chunk: string) => {
      this.buffer += chunk;
      let nl = this.buffer.indexOf("\n");
      while (nl >= 0) {
        const line = this.buffer.slice(0, nl).trim();
        this.buffer = this.buffer.slice(nl + 1);
        if (line.length > 0 && this.waiters.length > 0) {
          const waiter = this.waiters.shift()!;
          waiter.resolve(line);
        }
        nl = this.buffer.indexOf("\n");
      }
    });
    const fail = (err: Error) => {
      this.socket = null;
      for (const waiter of this.waiters.splice(0)) waiter.reject(err);
    };
    sock.on("error", fail);
    sock.on("close", () => fail(new Error(`${this.testClass} closed the connection`)));
    this.socket = sock;
  }

  async request<T>(payload: Record<string, unknown>): Promise<T> {
    await this.ensureStarted();
    const replyPromise = new Promise<string>((resolve, reject) => {
      this.waiters.push({ resolve, reject });
    });
    this.socket!.write(JSON.stringify(payload) + "\n");
    const raw = await replyPromise;
    const reply = JSON.parse(raw);
    if (reply?.bridgeError) throw new Error(reply.bridgeError);
    return reply as T;
  }
}
