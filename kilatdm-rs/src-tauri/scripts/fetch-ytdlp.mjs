#!/usr/bin/env node
/**
 * Unduh biner yt-dlp versi pin ke src-tauri/binaries sebelum `cargo tauri build`.
 *
 * Dipanggil otomatis via build.beforeBuildCommand pada tauri.conf.json.
 * Placeholder 0-byte di repo (agar tauri::generate_context! lolos saat cargo
 * check) ditimpa dengan biner asli yang diverifikasi SHA-256.
 *
 * Lewati dengan env KILATDM_SKIP_YTDLP_FETCH=1 (mis. build offline).
 */

import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { execSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

const VERSION = "2026.12.12";
const BASE = `https://github.com/yt-dlp/yt-dlp/releases/download/${VERSION}`;

if (process.env.KILATDM_SKIP_YTDLP_FETCH === "1") {
  console.log("fetch-ytdlp: dilewati (KILATDM_SKIP_YTDLP_FETCH=1)");
  process.exit(0);
}

/** Triple host dari rustc; bila tak tersedia, pakai peta statis milik runner CI. */
function hostTriple() {
  try {
    const out = execSync("rustc -vV", { encoding: "utf8" });
    const m = out.match(/^host:\s*(\S+)/m);
    if (m) return m[1];
  } catch {
    /* rustc tidak ada di PATH — pakai peta statis di bawah */
  }
  if (process.platform === "win32") return "x86_64-pc-windows-msvc";
  if (process.platform === "darwin") {
    return process.arch === "arm64" ? "aarch64-apple-darwin" : "x86_64-apple-darwin";
  }
  return process.arch === "arm64" ? "aarch64-unknown-linux-gnu" : "x86_64-unknown-linux-gnu";
}

const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");

async function unduh(url) {
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`HTTP ${res.status} pada ${url}`);
  return Buffer.from(await res.arrayBuffer());
}

const isWin = process.platform === "win32";
const asset =
  isWin ? "yt-dlp.exe" : process.platform === "darwin" ? "yt-dlp_macos" : "yt-dlp_linux";
const binariesDir = join(fileURLToPath(new URL("..", import.meta.url)), "binaries");
const sidecar = join(binariesDir, `yt-dlp-${hostTriple()}${isWin ? ".exe" : ""}`);

// Hash resmi aset dari SHA2-256SUMS (unduhan kecil, selalu segar).
const sums = await unduh(`${BASE}/SHA2-256SUMS`);
const baris = sums
  .toString("utf8")
  .split("\n")
  .find((l) => l.replace(/^\S+\s+\*?/, "") === asset);
if (!baris) {
  throw new Error(`fetch-ytdlp: hash ${asset} tidak ada di SHA2-256SUMS ${VERSION}`);
}
const harap = baris.split(/\s+/)[0];

// Biner lokal yang sudah cocok tak perlu diunduh ulang (build berulang hemat).
if (existsSync(sidecar) && sha256(readFileSync(sidecar)) === harap) {
  console.log(`fetch-ytdlp: yt-dlp ${VERSION} sudah ada & cocok SHA-256 -> ${sidecar}`);
  process.exit(0);
}

console.log(`fetch-ytdlp: mengunduh ${asset} (pin ${VERSION}) ...`);
const biner = await unduh(`${BASE}/${asset}`);
const dapat = sha256(biner);
if (dapat !== harap) {
  throw new Error(`fetch-ytdlp: SHA-256 tidak cocok — harap ${harap}, dapat ${dapat}`);
}

mkdirSync(binariesDir, { recursive: true });
writeFileSync(sidecar, biner);
if (!isWin) chmodSync(sidecar, 0o755);
console.log(`fetch-ytdlp: yt-dlp ${VERSION} terverifikasi SHA-256 -> ${sidecar}`);
