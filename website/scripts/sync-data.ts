import fs from "node:fs";
import path from "node:path";

const WEBSITE_DIR = path.resolve(import.meta.dir, "..");
const REPO_ROOT = path.resolve(WEBSITE_DIR, "..");
const OUT_FILE = path.join(WEBSITE_DIR, "src", "generated", "site-data.json");

const GITHUB_BLOB_BASE = "https://github.com/iarley0/NestJX/blob/main";

type ScenarioId = "edge_gzip" | "edge_br" | "json" | "validate" | "compression";
type AdapterId = "nestjs-express" | "nestjs-fastify" | "nestjx" | "nestjx-native";

const ADAPTER_ORDER: AdapterId[] = [
  "nestjs-express",
  "nestjs-fastify",
  "nestjx",
  "nestjx-native",
];

interface RawRecord {
  adapter: string;
  scenario: string;
  compression: string | null;
  compressionLevel: number | null;
  offeredRps: number;
  p95Ms: number;
  p99Ms: number;
  memoryPeakBytes: number;
  cpuSecondsPerMillion: number;
  passedSlo: boolean;
  unexpectedErrors: number;
  timeouts: number;
  oom: boolean;
}

interface RawBenchFile {
  metadata: {
    sourceCommit: string;
    workingTreeDirty: boolean;
    applicationRuntime?: string;
    rustc?: string;
    frameworkVersions?: Record<string, string>;
    startedAt?: string;
    slo?: { p95Ms: number; p99Ms: number; maxUnexpectedErrorRate: number };
  };
  settings?: {
    warmupSeconds?: number;
    durationSeconds?: number;
    repetitions?: number;
  };
  records: RawRecord[];
}

export interface GeneratedRow {
  adapter: AdapterId;
  label: string;
  rps: number;
  cap: boolean;
  p95: number;
  p99: number;
  ram: number;
  cpu: number;
  nextStepRps: number | null;
  nextStepPassed: number | null;
  nextStepTotal: number | null;
  nextStepErrors: number;
  nextStepTimeouts: number;
  nextStepOom: boolean;
}

export interface GeneratedScenario {
  id: ScenarioId;
  sourceFile: string;
  sourceUrl: string;
  commit: string;
  nestjxVersion: string;
  workingTreeDirty: boolean;
  ladderRates: number[];
  ladderLabel: string;
  samplesPassed: number;
  samplesTotal: number;
  rows: GeneratedRow[];
}

export interface GeneratedCrate {
  id: string;
  deps: string[];
}

function readJson<T>(filePath: string): T {
  return JSON.parse(fs.readFileSync(filePath, "utf8")) as T;
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return 0;
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? sorted[mid]!
    : (sorted[mid - 1]! + sorted[mid]!) / 2;
}

function round(value: number, digits: number): number {
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

function formatShortRate(rate: number): string {
  if (rate >= 1000 && rate % 1000 === 0) return `${rate / 1000}k`;
  return rate.toLocaleString("en-US");
}

function parseWorkspaceVersion(): string {
  const pkgPath = path.join(REPO_ROOT, "packages", "platform-rust", "package.json");
  const pkg = readJson<{ version: string }>(pkgPath);

  const cargoPath = path.join(REPO_ROOT, "Cargo.toml");
  const cargoText = fs.readFileSync(cargoPath, "utf8");
  const wsSection = cargoText.split("[workspace.package]")[1]?.split(/^\[/m)[0] ?? "";
  const cargoMatch = wsSection.match(/^\s*version\s*=\s*"([^"]+)"/m);
  const cargoVersion = cargoMatch?.[1];

  if (!cargoVersion) {
    throw new Error(`Could not read [workspace.package].version from ${cargoPath}`);
  }
  if (pkg.version !== cargoVersion) {
    throw new Error(
      `Version mismatch: packages/platform-rust/package.json (${pkg.version}) != Cargo.toml (${cargoVersion})`,
    );
  }
  return pkg.version;
}

function parseBinarySize(): {
  bytes: number;
  bytesFormatted: string;
  bytesFormattedPt: string;
  kib: string;
  mib: number;
  mibEn: string;
  mibPt: string;
  cliSizeLine: string;
  path: string;
} {
  const readmePath = path.join(REPO_ROOT, "README.md");
  const readme = fs.readFileSync(readmePath, "utf8");
  const match = readme.match(/\*\*([\d,]+)\s+bytes\s+\(([\d.]+)\s+MiB\)\*\*/);
  if (!match?.[1]) {
    throw new Error(`Could not find release binary size in ${readmePath}`);
  }
  const bytes = Number(match[1].replaceAll(",", ""));
  if (!Number.isFinite(bytes) || bytes <= 0) {
    throw new Error(`Invalid binary byte size parsed from README.md: ${match[1]}`);
  }
  // Exact integer arithmetic matching crates/nestjx-cli/src/build.rs
  const total = BigInt(bytes);
  const kibHundredths = (total * 100n) / 1024n;
  const mibHundredthsTrunc = (total * 100n) / 1_048_576n;
  const kib = `${kibHundredths / 100n}.${String(kibHundredths % 100n).padStart(2, "0")}`;
  const mibCliEn = `${mibHundredthsTrunc / 100n}.${String(mibHundredthsTrunc % 100n).padStart(2, "0")}`;
  const mibRounded = Math.round((bytes / 1_048_576) * 100) / 100;
  const mibEn = mibRounded.toFixed(2);
  const mibPt = mibEn.replace(".", ",");

  return {
    bytes,
    bytesFormatted: bytes.toLocaleString("en-US"),
    bytesFormattedPt: bytes.toLocaleString("pt-BR"),
    kib,
    mib: mibRounded,
    mibEn,
    mibPt,
    cliSizeLine: `Size:   ${bytes} bytes (${kib} KiB / ${mibCliEn} MiB)`,
    path: "target/release/native-rest-api",
  };
}

function parseCrates(): GeneratedCrate[] {
  const cratesDir = path.join(REPO_ROOT, "crates");
  const entries = fs
    .readdirSync(cratesDir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .sort((a, b) => a.name.localeCompare(b.name));

  const crates: GeneratedCrate[] = [];
  for (const entry of entries) {
    const manifestPath = path.join(cratesDir, entry.name, "Cargo.toml");
    if (!fs.existsSync(manifestPath)) continue;
    const text = fs.readFileSync(manifestPath, "utf8");

    const nameMatch = text.match(/^\s*name\s*=\s*"([^"]+)"/m);
    const id = nameMatch?.[1] ?? entry.name;

    // Extract only the [dependencies] section (ignore dev/build deps).
    const sections = text.split(/^(?=\[[^\]]+\])/m);
    const depsSection = sections.find((s) => /^\[dependencies\]\s*$/m.test(s.split("\n")[0] ?? "")) ?? "";
    const deps: string[] = [];
    for (const line of depsSection.split("\n")) {
      const m = line.match(/^\s*(nestjx-[a-z0-9-]+)(?:\.workspace)?\s*=/);
      if (m?.[1] && !deps.includes(m[1])) {
        deps.push(m[1]);
      }
    }
    deps.sort();
    crates.push({ id, deps });
  }
  return crates;
}

const SCENARIO_FILTERS: Record<
  ScenarioId,
  (r: RawRecord) => boolean
> = {
  edge_gzip: (r) => r.scenario === "edge-offload" && r.compression === "gzip" && r.offeredRps > 0,
  edge_br: (r) => r.scenario === "edge-offload" && r.compression === "br" && r.offeredRps > 0,
  json: (r) => r.scenario === "json" && r.offeredRps > 0,
  validate: (r) => r.scenario === "validate" && r.offeredRps > 0,
  compression: (r) => r.scenario === "compression" && r.compression === "gzip" && r.offeredRps > 0,
};

function parseBenchmarks(): {
  scenarios: GeneratedScenario[];
  benchNestjxVersions: string[];
  commitRange: string;
  env: {
    node: string;
    nestjs: string;
    rustc: string;
  };
} {
  const resultsDir = path.join(REPO_ROOT, "benchmarks", "results");
  const files = fs
    .readdirSync(resultsDir)
    .filter((f) => f.startsWith("cost-efficiency-") && f.endsWith(".json"))
    .sort()
    .reverse(); // newest timestamp first

  const parsedFiles = files.map((file) => ({
    file,
    data: readJson<RawBenchFile>(path.join(resultsDir, file)),
  }));

  const scenarios: GeneratedScenario[] = [];
  const usedVersions = new Set<string>();
  const usedCommits: { commit: string; startedAt: string }[] = [];
  let envNode = "v24.24.0";
  let envNestjs = "12.7.2";
  let envRustc = "1.100.1";

  const order: ScenarioId[] = ["edge_gzip", "edge_br", "json", "validate", "compression"];

  for (const id of order) {
    const filter = SCENARIO_FILTERS[id];
    const match = parsedFiles.find(({ data }) => {
      if (data.metadata.workingTreeDirty) return false;
      const relevant = data.records.filter(filter);
      if (relevant.length === 0) return false;
      const adapters = new Set(relevant.map((r) => r.adapter));
      return ADAPTER_ORDER.every((a) => adapters.has(a));
    });

    if (!match) {
      throw new Error(`No clean 4-tier benchmark JSON found for scenario "${id}"`);
    }

    const { file, data } = match;
    const relevant = data.records.filter(filter);
    const ladderRates = [...new Set(relevant.map((r) => r.offeredRps))].sort((a, b) => a - b);
    const maxLadderRate = ladderRates[ladderRates.length - 1] ?? 0;
    const minLadderRate = ladderRates[0] ?? 0;

    const commit = data.metadata.sourceCommit.slice(0, 7);
    const nestjxVersion = data.metadata.frameworkVersions?.nestjx ?? "unknown";
    usedVersions.add(nestjxVersion);
    if (!usedCommits.some((c) => c.commit === commit)) {
      usedCommits.push({ commit, startedAt: data.metadata.startedAt ?? "" });
    }
    if (data.metadata.applicationRuntime) envNode = data.metadata.applicationRuntime;
    if (data.metadata.frameworkVersions?.["@nestjs/core"]) {
      envNestjs = data.metadata.frameworkVersions["@nestjs/core"];
    }
    if (data.metadata.rustc) {
      const m = data.metadata.rustc.match(/(\d+\.\d+\.\d+)/);
      if (m?.[1]) envRustc = m[1];
    }

    const rows: GeneratedRow[] = ADAPTER_ORDER.map((adapter) => {
      const byRate = new Map<number, RawRecord[]>();
      for (const r of relevant) {
        if (r.adapter !== adapter) continue;
        const list = byRate.get(r.offeredRps) ?? [];
        list.push(r);
        byRate.set(r.offeredRps, list);
      }

      const rates = [...byRate.keys()].sort((a, b) => a - b);
      let maxPassRate: number | null = null;
      for (const rate of rates) {
        const grp = byRate.get(rate) ?? [];
        if (grp.length > 0 && grp.every((x) => x.passedSlo)) {
          maxPassRate = rate;
        }
      }

      if (maxPassRate === null) {
        throw new Error(`Adapter ${adapter} had zero all-pass rates in ${file} (${id})`);
      }

      const winGroup = byRate.get(maxPassRate) ?? [];
      const nextRate = rates.find((r) => r > maxPassRate!) ?? null;
      const nextGroup = nextRate !== null ? (byRate.get(nextRate) ?? []) : [];

      return {
        adapter,
        label: adapter === "nestjx" ? "nestjx (offload)" : adapter,
        rps: maxPassRate,
        cap: maxPassRate === maxLadderRate && maxLadderRate > 0,
        p95: round(median(winGroup.map((x) => x.p95Ms)), 2),
        p99: round(median(winGroup.map((x) => x.p99Ms)), 2),
        ram: round(median(winGroup.map((x) => x.memoryPeakBytes / 1_048_576)), 1),
        cpu: round(median(winGroup.map((x) => x.cpuSecondsPerMillion)), 1),
        nextStepRps: nextRate,
        nextStepPassed: nextRate !== null ? nextGroup.filter((x) => x.passedSlo).length : null,
        nextStepTotal: nextRate !== null ? nextGroup.length : null,
        nextStepErrors: nextGroup.reduce((acc, x) => acc + x.unexpectedErrors, 0),
        nextStepTimeouts: nextGroup.reduce((acc, x) => acc + x.timeouts, 0),
        nextStepOom: nextGroup.some((x) => x.oom),
      };
    });

    const ladderLabel =
      id === "json" || id === "validate"
        ? `${formatShortRate(minLadderRate)} → ${formatShortRate(maxLadderRate)} RPS`
        : `${minLadderRate.toLocaleString("en-US")} → ${maxLadderRate.toLocaleString("en-US")} RPS`;

    scenarios.push({
      id,
      sourceFile: file,
      sourceUrl: `${GITHUB_BLOB_BASE}/benchmarks/results/${file}`,
      commit,
      nestjxVersion,
      workingTreeDirty: data.metadata.workingTreeDirty,
      ladderRates,
      ladderLabel,
      samplesPassed: relevant.filter((r) => r.passedSlo).length,
      samplesTotal: relevant.length,
      rows,
    });
  }

  usedCommits.sort((a, b) => a.startedAt.localeCompare(b.startedAt));
  const commitRange =
    usedCommits.length > 1
      ? `${usedCommits[0]!.commit}–${usedCommits[usedCommits.length - 1]!.commit}`
      : (usedCommits[0]?.commit ?? "");

  return {
    scenarios,
    benchNestjxVersions: [...usedVersions],
    commitRange,
    env: { node: envNode, nestjs: envNestjs, rustc: envRustc },
  };
}

function main() {
  const version = parseWorkspaceVersion();
  const binary = parseBinarySize();
  const crates = parseCrates();
  const benchmarks = parseBenchmarks();

  const payload = {
    version,
    binary,
    crates,
    benchmarks,
  };

  fs.mkdirSync(path.dirname(OUT_FILE), { recursive: true });
  fs.writeFileSync(OUT_FILE, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
  console.log(
    `[sync-data] v${version} · ${crates.length} crates · ${benchmarks.scenarios.length} benchmark scenarios · ${binary.mibEn} MiB ELF -> src/generated/site-data.json`,
  );
}

main();
