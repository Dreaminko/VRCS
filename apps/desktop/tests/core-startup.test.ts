import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const bundle = await build({
  stdin: {
    contents: `export * from "./src/core-client/startup-api.ts";`,
    resolveDir: fileURLToPath(new URL("..", import.meta.url)),
  },
  bundle: true,
  write: false,
  format: "esm",
  platform: "node",
  define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
});

const { CORE_STARTUP_CHANGED_EVENT, watchCoreStartup } = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
) as typeof import("../src/core-client/startup-api.ts");

test("watchCoreStartup uses Tauri push event without scheduling polling timers", async () => {
  const states: string[] = [];
  let listener: ((event: { payload: { state: "starting" | "ready" | "failed"; error: string | null } }) => void) | undefined;
  let unlistened = false;
  let scheduledTimers = 0;

  const stop = watchCoreStartup(
    {
      onState: (startup) => states.push(startup.state),
      onError: (reason) => assert.fail(`Unexpected startup error: ${String(reason)}`),
    },
    {
      isTauri: () => true,
      listen: async (event, handler) => {
        assert.equal(event, CORE_STARTUP_CHANGED_EVENT);
        listener = handler;
        return () => {
          unlistened = true;
        };
      },
      initializeCoreApi: async () => {},
      coreStartup: async () => ({ state: "starting", error: null }),
      setTimeout: () => {
        scheduledTimers += 1;
        return scheduledTimers;
      },
      clearTimeout: () => {},
    },
  );

  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(states, ["starting"]);
  assert.equal(scheduledTimers, 0);
  if (!listener) {
    assert.fail("Expected core-startup-changed listener to be registered");
  }

  listener({ payload: { state: "ready", error: null } });
  assert.deepEqual(states, ["starting", "ready"]);
  assert.equal(unlistened, true);
  stop();
});

test("watchCoreStartup handles immediate ready state and cleans up listener", async () => {
  const states: string[] = [];
  let unlistened = false;

  const stop = watchCoreStartup(
    {
      onState: (startup) => states.push(startup.state),
      onError: (reason) => assert.fail(`Unexpected startup error: ${String(reason)}`),
    },
    {
      isTauri: () => true,
      listen: async () => () => {
        unlistened = true;
      },
      initializeCoreApi: async () => {},
      coreStartup: async () => ({ state: "ready", error: null }),
      setTimeout: () => 1,
      clearTimeout: () => {},
    },
  );

  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(states, ["ready"]);
  assert.equal(unlistened, true);
  stop();
});
