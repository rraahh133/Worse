#!/usr/bin/env node
// Publishes the local Windows release build to the rolling GitHub prerelease `nightly`
// (read by apps/harness-slint/src/release_update/nightly.rs when Settings › Updates is on Nightly).
// Usage (after `cargo build --release -p harness-slint --bins`): node scripts/publish-nightly.mjs
// Needs the GitHub CLI logged in (`gh auth status`). No token is read or stored here.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = "rraahh133/Worse";
const TAG = "nightly";
const ASSET = "Worse-Harness-nightly-windows-x64.zip";
const MEMBER = "Worse-Harness.exe";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const exe = join(root, "target", "release", "harness-slint.exe");
const work = join(root, "target", "nightly");

if (process.platform !== "win32") {
  console.error("publish-nightly: Windows builds only");
  process.exit(1);
}

const run = (cmd, args, opts = {}) =>
  (execFileSync(cmd, args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], ...opts }) ?? "").trim();
const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

const cargo = readFileSync(join(root, "apps", "harness-slint", "Cargo.toml"), "utf8");
const version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) throw new Error("version not found in apps/harness-slint/Cargo.toml");
const commit = run("git", ["rev-parse", "--short", "HEAD"]);
const dirty = run("git", ["status", "--porcelain", "--untracked-files=no"]) !== "";
const built = statSync(exe).mtime.toISOString();

rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
copyFileSync(exe, join(work, MEMBER));
// Windows' own bsdtar writes zip archives (-a picks the format from the extension).
const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
run(tar, ["-a", "-cf", ASSET, MEMBER], { cwd: work });

const manifest = {
  version,
  sha256: sha256(join(work, MEMBER)),
  zipSha256: sha256(join(work, ASSET)),
  commit: dirty ? `${commit}-dirty` : commit,
  built,
  asset: ASSET,
};
writeFileSync(join(work, "nightly.json"), JSON.stringify(manifest, null, 2) + "\n");

let exists = true;
try {
  run("gh", ["release", "view", TAG, "-R", REPO, "--json", "tagName"]);
} catch {
  exists = false;
}
const notes = `Rolling nightly build of Worse Harness for Windows x64 (portable exe).\n\nCommit ${manifest.commit}, built ${built}.\nTurn it on in Settings › General › Live update channel › Nightly.`;
if (!exists) {
  run("gh", ["release", "create", TAG, "-R", REPO, "--prerelease", "--target", "main", "--title", "Nightly", "--notes", notes]);
}
// Zip first, manifest last: a client never sees a manifest whose zip is not uploaded yet.
run("gh", ["release", "upload", TAG, join(work, ASSET), "-R", REPO, "--clobber"], { stdio: ["ignore", "inherit", "inherit"] });
run("gh", ["release", "upload", TAG, join(work, "nightly.json"), "-R", REPO, "--clobber"], { stdio: ["ignore", "inherit", "inherit"] });
if (exists) {
  run("gh", ["release", "edit", TAG, "-R", REPO, "--prerelease", "--notes", notes]);
}
const mb = (statSync(join(work, ASSET)).size / 1048576).toFixed(1);
console.log(`nightly published: ${manifest.commit} (${version}), ${ASSET} ${mb} MB`);
