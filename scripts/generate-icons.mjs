import { execFileSync } from "node:child_process";
import { copyFileSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const appRoot = resolve(root, "apps/desktop");
const iconsDir = resolve(appRoot, "src-tauri/icons");
const source = resolve(iconsDir, "app-icon.svg");
const masterDir = resolve(iconsDir, ".master");
const pnpm = process.platform === "win32" ? "pnpm.cmd" : "pnpm";

function runTauriIcon(outputArgs) {
  execFileSync(
    pnpm,
    ["exec", "tauri", "icon", source, "--output", ...outputArgs],
    {
      cwd: appRoot,
      stdio: "inherit",
    },
  );
}

runTauriIcon([iconsDir]);
rmSync(resolve(iconsDir, "android"), { recursive: true, force: true });
rmSync(resolve(iconsDir, "ios"), { recursive: true, force: true });

rmSync(masterDir, { recursive: true, force: true });
runTauriIcon([masterDir, "--png", "1024"]);
copyFileSync(
  resolve(masterDir, "1024x1024.png"),
  resolve(iconsDir, "icon-1024.png"),
);
rmSync(masterDir, { recursive: true, force: true });
