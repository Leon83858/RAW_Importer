import { spawn, spawnSync } from "node:child_process";
import { createServer } from "node:net";
import { access, mkdir, mkdtemp, readdir, readFile, rm, stat, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";

const npmCli = process.env.npm_execpath;
if (!npmCli) {
  throw new Error("Run the E2E suite with `npm run test:e2e`");
}
if (process.platform !== "linux" && process.platform !== "win32") {
  throw new Error("Native tauri-driver E2E is supported on Linux and Windows only");
}

const repo = process.cwd();
const tempRoot = await mkdtemp(join(tmpdir(), "raw-importer-e2e-"));
const source = join(tempRoot, "source");
const destination = join(tempRoot, "destination");
const appData = join(tempRoot, "app-data");
const binary = resolve(
  repo,
  "target",
  "debug",
  process.platform === "win32" ? "raw-importer-app.exe" : "raw-importer-app",
);
const env = {
  ...process.env,
  RAW_IMPORTER_TEST_DATA_DIR: appData,
  VITE_E2E_SOURCE_DIR: source,
  VITE_E2E_DESTINATION_DIR: destination,
};

function runNpm(args) {
  const result = spawnSync(process.execPath, [npmCli, ...args], {
    cwd: repo,
    env,
    stdio: "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`npm ${args.join(" ")} failed with exit code ${result.status ?? "unknown"}`);
  }
}

async function getFreePort() {
  const server = createServer();
  await new Promise((resolveListen, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolveListen);
  });
  const address = server.address();
  if (!address || typeof address === "string") {
    server.close();
    throw new Error("Could not reserve a WebDriver port");
  }
  await new Promise((resolveClose, reject) => {
    server.close((error) => (error ? reject(error) : resolveClose()));
  });
  return address.port;
}

class WebDriverError extends Error {
  constructor(payload, status) {
    super(payload.value?.message ?? `WebDriver request failed with HTTP ${status}`);
    this.code = payload.value?.error;
  }
}

async function request(baseUrl, method, path, body) {
  const response = await fetch(`${baseUrl}${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const payload = await response.json();
  if (!response.ok || payload.value?.error) {
    throw new WebDriverError(payload, response.status);
  }
  return payload.value;
}

async function listFiles(directory) {
  const files = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...(await listFiles(path)));
    else if (entry.isFile()) files.push(path);
  }
  return files;
}

async function runNativeImport() {
  const port = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;
  const driver = spawn("tauri-driver", ["--port", String(port)], { stdio: "inherit", env });
  let driverFailure;
  driver.on("error", (error) => {
    driverFailure = error;
  });

  let sessionId;
  try {
    const deadline = Date.now() + 30_000;
    let ready = false;
    while (Date.now() < deadline) {
      if (driverFailure) throw driverFailure;
      if (driver.exitCode !== null) throw new Error(`tauri-driver exited with ${driver.exitCode}`);
      try {
        const status = await request(baseUrl, "GET", "/status");
        if (status.ready) {
          ready = true;
          break;
        }
      } catch (error) {
        if (!(error instanceof TypeError)) throw error;
      }
      await new Promise((resolveDelay) => setTimeout(resolveDelay, 250));
    }
    if (!ready) throw new Error("tauri-driver did not become ready");

    const session = await request(baseUrl, "POST", "/session", {
      capabilities: {
        alwaysMatch: {
          browserName: "wry",
          "tauri:options": { application: binary, webviewOptions: {} },
        },
      },
    });
    sessionId = session.sessionId;
    if (!sessionId) throw new Error("tauri-driver returned no WebDriver session ID");

    const command = (method, path, body) =>
      request(baseUrl, method, `/session/${sessionId}${path}`, body);
    const find = async (selector) => {
      const result = await command("POST", "/element", {
        using: "css selector",
        value: selector,
      });
      const id = result["element-6066-11e4-a52e-4f735466cecf"];
      if (!id) throw new Error(`WebDriver returned no element ID for ${selector}`);
      return id;
    };
    const click = async (selector) => {
      const id = await find(selector);
      await command("POST", `/element/${id}/click`, {});
    };
    const waitForElement = async (selector, timeout = 30_000) => {
      const deadline = Date.now() + timeout;
      while (Date.now() < deadline) {
        try {
          return await find(selector);
        } catch (error) {
          if (!(error instanceof WebDriverError) || error.code !== "no such element") throw error;
          await new Promise((resolveDelay) => setTimeout(resolveDelay, 250));
        }
      }
      throw new Error(`Timed out waiting for ${selector}`);
    };
    const waitForEnabled = async (selector, timeout = 30_000) => {
      const deadline = Date.now() + timeout;
      while (Date.now() < deadline) {
        const id = await waitForElement(selector, Math.min(5_000, deadline - Date.now()));
        if (await command("GET", `/element/${id}/enabled`)) return;
        await new Promise((resolveDelay) => setTimeout(resolveDelay, 250));
      }
      throw new Error(`Timed out waiting for ${selector} to be enabled`);
    };
    const waitForText = async (selector, expected, timeout = 120_000) => {
      const deadline = Date.now() + timeout;
      while (Date.now() < deadline) {
        const id = await waitForElement(selector, Math.min(5_000, deadline - Date.now()));
        const text = await command("GET", `/element/${id}/text`);
        if (text === expected) return;
        await new Promise((resolveDelay) => setTimeout(resolveDelay, 250));
      }
      throw new Error(`Timed out waiting for ${selector} to equal ${JSON.stringify(expected)}`);
    };

    await waitForElement('[data-testid="dismiss-update-prompt"]');
    await click('[data-testid="dismiss-update-prompt"]');
    await waitForElement('[data-testid="choose-source"]');
    await click('[data-testid="choose-source"]');
    await waitForElement('[data-testid="choose-destination"]');
    await click('[data-testid="choose-destination"]');
    await waitForEnabled('[data-testid="create-preview"]');
    await click('[data-testid="create-preview"]');
    await waitForElement('[data-testid="start-import"]', 60_000);
    await click('[data-testid="start-import"]');
    await waitForText('[data-testid="import-state"]', "Completed");

    const outputFiles = await listFiles(destination);
    if (outputFiles.length !== 2) {
      throw new Error(`Expected two imported files, found ${outputFiles.length}`);
    }
    for (const [name, expected] of [
      ["IMG_0001.ARW", Buffer.from("RAW Importer E2E fixture 1\n")],
      ["IMG_0002.ARW", Buffer.from("RAW Importer E2E fixture 2\n")],
    ]) {
      const output = outputFiles.find((path) => basename(path) === name);
      if (!output) throw new Error(`${name} was not imported`);
      const actual = await readFile(output);
      if (!actual.equals(expected)) throw new Error(`${name} contents differ from the source`);
    }
    await waitForElement(".progress-view .result-success");
    await access(join(appData, "config", "settings.json"));
    if ((await stat(join(appData, "history.sqlite"))).size === 0) {
      throw new Error("Import history database is empty");
    }
    if ((await stat(join(appData, "recovery-journal.jsonl"))).size === 0) {
      throw new Error("Recovery journal is empty");
    }
  } finally {
    if (sessionId) await request(baseUrl, "DELETE", `/session/${sessionId}`).catch((error) => {
      console.error("Could not close the WebDriver session:", error);
    });
    driver.kill();
  }
}

try {
  await Promise.all([
    mkdir(source, { recursive: true }),
    mkdir(destination, { recursive: true }),
    mkdir(appData, { recursive: true }),
  ]);
  const files = [
    ["IMG_0001.ARW", Buffer.from("RAW Importer E2E fixture 1\n")],
    ["IMG_0002.ARW", Buffer.from("RAW Importer E2E fixture 2\n")],
  ];
  const fixedTime = new Date("2025-03-04T12:00:00Z");
  await Promise.all(
    files.map(async ([name, contents]) => {
      const path = join(source, name);
      await writeFile(path, contents);
      await utimes(path, fixedTime, fixedTime);
    }),
  );

  runNpm([
    "run",
    "tauri",
    "--",
    "build",
    "--debug",
    "--no-bundle",
    "--features",
    "e2e",
    "--config",
    "src-tauri/tauri.e2e.conf.json",
  ]);
  await access(binary);
  await runNativeImport();
  console.log("Native Tauri import E2E passed");
} finally {
  await rm(tempRoot, { recursive: true, force: true });
}
