import { watch } from "node:fs";
import { spawn } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const app = join(root, "target/ardia-dev/Ardia.app/Contents/MacOS/ardia");
const data = join(process.env.HOME, "Library/Caches/Ardia Dev Test");
const watched = ["crates", "third_party/gpui", "packages/core-rs", "packages/ardiacore"];
const watchers = [];
let appProcess;
let timer;
let requested = true;
let rebuilding = false;
let closing = false;

function command(program, args) {
  return new Promise((resolveCommand, rejectCommand) => {
    const child = spawn(program, args, { cwd: root, stdio: "inherit" });
    child.once("error", rejectCommand);
    child.once("exit", (code) => resolveCommand(code ?? 1));
  });
}

function stopApp() {
  if (!appProcess) return Promise.resolve();
  const current = appProcess;
  appProcess = undefined;
  return new Promise((resolveStop) => {
    const timeout = setTimeout(() => current.kill("SIGKILL"), 5000);
    current.once("exit", () => {
      clearTimeout(timeout);
      resolveStop();
    });
    current.kill("SIGTERM");
  });
}

async function rebuild() {
  if (rebuilding || closing) return;
  rebuilding = true;
  while (requested && !closing) {
    requested = false;
    await stopApp();
    console.log("Building Ardia Dev…");
    const result = await command(join(root, "scripts/build-gpui-macos.sh"), ["--brand", "dev", "--out", "target/ardia-dev"]);
    if (result !== 0) {
      console.error(`Build failed with exit code ${result}. Waiting for another source change.`);
      continue;
    }
    if (closing) break;
    console.log("Starting Ardia Dev with a separate test profile.");
    const child = spawn(app, ["--background", "--data-dir", data], { cwd: root, stdio: "inherit" });
    appProcess = child;
    child.once("error", (error) => console.error(error));
    child.once("exit", () => {
      if (appProcess === child) appProcess = undefined;
    });
  }
  rebuilding = false;
}

function scheduleBuild() {
  if (closing) return;
  clearTimeout(timer);
  timer = setTimeout(() => {
    requested = true;
    void rebuild();
  }, 700);
}

for (const directory of watched) {
  watchers.push(watch(join(root, directory), { recursive: true }, scheduleBuild));
}
watchers.push(watch(root, (_event, filename) => {
  if (filename && ["Cargo.toml", "Cargo.lock"].includes(filename.toString())) scheduleBuild();
}));

async function shutdown() {
  if (closing) return;
  closing = true;
  clearTimeout(timer);
  for (const watcher of watchers) watcher.close();
  await stopApp();
  process.exit(0);
}

process.once("SIGINT", shutdown);
process.once("SIGTERM", shutdown);
console.log("Watching Ardia Rust sources. Press Ctrl-C to stop.");
void rebuild();
