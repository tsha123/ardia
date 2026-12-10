import assert from "node:assert/strict";
import { chmodSync, cpSync, existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import test from "node:test";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const installer = join(root, "scripts/install-gpui-daily.sh");

test("daily install removes the duplicate build output and staging bundles", (t) => {
  const work = mkdtempSync(join(tmpdir(), "gpui-daily-install-"));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const scripts = join(work, "scripts");
  const bin = join(work, "bin");
  const home = join(work, "home");
  const installed = join(home, "Applications", "Ardia.app");
  const output = join(work, "target", "ardia-daily");
  mkdirSync(scripts, { recursive: true });
  mkdirSync(bin, { recursive: true });
  mkdirSync(installed, { recursive: true });
  writeFileSync(join(installed, "version"), "old");
  cpSync(installer, join(scripts, "install-gpui-daily.sh"));
  writeFileSync(
    join(scripts, "build-gpui-macos.sh"),
    `#!/usr/bin/env bash
set -euo pipefail
out=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) out="$2"; shift 2 ;;
    *) shift ;;
  esac
done
mkdir -p "$out/Ardia.app"
printf new > "$out/Ardia.app/version"
`,
  );
  writeFileSync(join(bin, "ditto"), "#!/usr/bin/env bash\nset -euo pipefail\ncp -R \"$1\" \"$2\"\n");
  chmodSync(join(scripts, "build-gpui-macos.sh"), 0o755);
  chmodSync(join(bin, "ditto"), 0o755);

  const result = spawnSync("bash", [join(scripts, "install-gpui-daily.sh")], {
    cwd: work,
    encoding: "utf8",
    env: { ...process.env, HOME: home, PATH: `${bin}:${process.env.PATH}` },
  });

  assert.equal(result.status, 0, result.stderr);
  assert.equal(readFileSync(join(installed, "version"), "utf8"), "new");
  assert.equal(existsSync(output), false);
  assert.equal(existsSync(join(home, "Applications", ".Ardia.app.new")), false);
  assert.equal(existsSync(join(home, "Applications", ".Ardia.app.previous")), false);
});
