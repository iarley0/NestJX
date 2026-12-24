import tailwind from "bun-plugin-tailwind";
import { rm } from "node:fs/promises";
import path from "node:path";
import siteData from "./src/generated/site-data.json";

const outdir = path.join(process.cwd(), "dist");
await rm(outdir, { recursive: true, force: true });

const entrypoints = [...new Bun.Glob("src/**/*.html").scanSync()];

const result = await Bun.build({
  entrypoints,
  outdir,
  plugins: [tailwind],
  minify: true,
  target: "browser",
  sourcemap: "linked",
  define: {
    "process.env.NODE_ENV": JSON.stringify("production"),
  },
});

if (!result.success) {
  for (const log of result.logs) console.error(log);
  process.exit(1);
}

// Keep built HTML meta tags aligned with generated repo data.
const htmlPath = path.join(outdir, "index.html");
const jsonScenario = siteData.benchmarks.scenarios.find((s) => s.id === "json");
const brScenario = siteData.benchmarks.scenarios.find((s) => s.id === "edge_br");
const nativeJson = jsonScenario?.rows.find((r) => r.adapter === "nestjx-native");
const offloadBr = brScenario?.rows.find((r) => r.adapter === "nestjx");

if (nativeJson && offloadBr) {
  const rpsLabel = `${nativeJson.rps.toLocaleString("en-US")}${nativeJson.cap ? "+" : ""}`;
  const description = `NestJX v${siteData.version} — Dual-mode Rust HTTP & edge platform for NestJS. Offload TLS, HTTP/2, zlib-rs compression, JWT, rate limiting, and caching before V8 — or ship a pure-Rust backend in a ${siteData.binary.mibEn} MiB binary.`;
  const ogDescription = `Verified benchmarks on 1 vCPU / 256 MiB: ${rpsLabel} RPS native GET /json, ${nativeJson.ram.toFixed(1)} MiB RAM, ${offloadBr.p99.toFixed(2)} ms Brotli edge-offload p99, single ${siteData.binary.mibEn} MiB Linux x64 binary.`;

  let html = await Bun.file(htmlPath).text();
  html = html.replace(
    /(<meta\s+name="description"\s+content=")[^"]*(")/s,
    `$1${description}$2`,
  );
  html = html.replace(
    /(<meta\s+property="og:description"\s+content=")[^"]*(")/s,
    `$1${ogDescription}$2`,
  );
  await Bun.write(htmlPath, html);
}

for (const output of result.outputs) {
  console.log(
    ` ${path.relative(process.cwd(), output.path)}  ${(output.size / 1024).toFixed(1)} KB`,
  );
}
