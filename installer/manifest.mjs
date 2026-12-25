import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const [tag, output] = process.argv.slice(2);
if (!/^live-\d+-\d+$/.test(tag) || !output) throw Error("Expected release tag and output path");
const hash = path => createHash("sha256").update(readFileSync(path)).digest("hex");
const info = JSON.parse(readFileSync("release/version.json", "utf8").replace(/^\uFEFF/, ""));
const base = JSON.parse(readFileSync("installer/runtime-base.json", "utf8"));
if (info.shaders !== base.shaders || hash("installer/runtime-base.zip") !== base.sha256)
  throw Error("Runtime package does not match release metadata");
for (const file of ["installer/Whiskey.exe", "release/Whiskey.exe", "release/vodka.exe"]) {
  if (readFileSync(file).subarray(0, 2).toString() !== "MZ") throw Error("Invalid executable: " + file);
}
writeFileSync(output, JSON.stringify({
  schema: 1, tag, version: info.version,
  launcher: hash("release/Whiskey.exe"), core: hash("release/vodka.exe"), base
}, null, 2));
