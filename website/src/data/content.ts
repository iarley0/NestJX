import siteData from "@/generated/site-data.json";

export type Lang = "en" | "pt";

export type CodeMode = "offload" | "native";
export type BenchmarkScenarioId =
  | "edge_gzip"
  | "edge_br"
  | "json"
  | "validate"
  | "compression";
export type BenchmarkMetric = "rps" | "p99" | "ram" | "cpu";
export type PipelineScenarioId =
  | "rate_limit"
  | "bad_jwt"
  | "cache_hit"
  | "full_pass";
export type CliCommandId = "new" | "dev" | "build";

export interface LocalizedText {
  en: string;
  pt: string;
}

export interface CodeToken {
  cls:
    | "tok-kw"
    | "tok-ty"
    | "tok-str"
    | "tok-fn"
    | "tok-attr"
    | "tok-num"
    | "tok-cmt"
    | "tok-op"
    | "tok-plain";
  text: string;
}

export interface CodeTabData {
  id: CodeMode;
  filename: string;
  badge: string;
  languageLabel: string;
  caption: LocalizedText;
  metric: LocalizedText;
  lines: CodeToken[][];
  raw: string;
}

export interface BenchmarkRow {
  adapter: "nestjs-express" | "nestjs-fastify" | "nestjx" | "nestjx-native";
  label: string;
  rps: number;
  rpsLabel: string;
  cap?: boolean;
  p95: number;
  p99: number;
  ram: number;
  cpu: number;
  nextStepNote: LocalizedText;
}

export interface BenchmarkScenario {
  id: BenchmarkScenarioId;
  shortLabel: LocalizedText;
  title: LocalizedText;
  sourceFile: string;
  sourceUrl: string;
  commit: string;
  ladder: string;
  callout: LocalizedText;
  footnote: LocalizedText;
  caveat?: LocalizedText;
  rows: BenchmarkRow[];
}

export interface PipelineNodeDef {
  id: "ingress" | "ratelimit" | "jwt" | "cache" | "handler" | "compress";
  index: string;
  crate: string;
  title: string;
  detail: LocalizedText;
  side: "rust" | "dispatch";
}

export interface PipelineScenario {
  id: PipelineScenarioId;
  pill: LocalizedText;
  statusCode: string;
  statusLabel: string;
  tone: "verdigris" | "rust";
  v8Crossings: 0 | 1;
  v8Badge: LocalizedText;
  shortCircuitNode: PipelineNodeDef["id"] | null;
  activeNodes: PipelineNodeDef["id"][];
  skippedNodes: PipelineNodeDef["id"][];
  travelStopIndex: number;
  requestSample: string;
  explanation: LocalizedText;
  headers: string[];
  metricLine: string;
}

export interface CrateDef {
  id: string;
  plane: "foundation" | "edge" | "native" | "bridge";
  summary: LocalizedText;
  keyTypes: string;
  deps: string[];
}

type GeneratedScenario = (typeof siteData.benchmarks.scenarios)[number];
type GeneratedRow = GeneratedScenario["rows"][number];

export const SITE_VERSION = siteData.version;
export const BINARY_SIZE = siteData.binary;
export const BENCHMARK_ENV = siteData.benchmarks.env;

export const GITHUB_URL = "https://github.com/iarley0/NestJX";
export const BENCHMARKS_URL =
  "https://github.com/iarley0/NestJX/tree/main/benchmarks/results";
export const EXAMPLES_URL = "https://github.com/iarley0/NestJX/tree/main/examples";
export const DOCS_ARCH_URL =
  "https://github.com/iarley0/NestJX/blob/main/docs/architecture.md";
export const DOCS_PERF_URL =
  "https://github.com/iarley0/NestJX/blob/main/docs/performance.md";

function fmtEn(n: number, digits = 0): string {
  return n.toLocaleString("en-US", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

function fmtPt(n: number, digits = 0): string {
  return n.toLocaleString("pt-BR", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

function fmtRatio(a: number, b: number, lang: Lang): string {
  const ratio = b > 0 ? a / b : 0;
  const rounded =
    ratio >= 10 ? Math.round(ratio).toString() : ratio.toFixed(ratio % 1 === 0 ? 0 : 1);
  const clean = rounded.replace(/\.0$/, "");
  return lang === "pt" ? clean.replace(".", ",") : clean;
}

function fmtPctLower(a: number, b: number): number {
  return b > 0 ? Math.round(((b - a) / b) * 100) : 0;
}

function getScenario(id: BenchmarkScenarioId): GeneratedScenario {
  const found = siteData.benchmarks.scenarios.find((s) => s.id === id);
  if (!found) {
    throw new Error(`Missing benchmark scenario "${id}" in generated site-data.json`);
  }
  return found;
}

function getRow(
  sc: GeneratedScenario,
  adapter: GeneratedRow["adapter"],
): GeneratedRow {
  const found = sc.rows.find((r) => r.adapter === adapter);
  if (!found) {
    throw new Error(`Missing adapter "${adapter}" in benchmark scenario "${sc.id}"`);
  }
  return found;
}

function buildNextStepNote(row: GeneratedRow): LocalizedText {
  if (row.cap || row.nextStepRps === null) {
    const passCount = row.nextStepTotal ?? 3;
    return {
      en: `Right-censored at ladder cap (${passCount}/${passCount} pass)`,
      pt: `Teto da escada atingido (${passCount}/${passCount} passaram)`,
    };
  }
  const reasonsEn: string[] = [];
  const reasonsPt: string[] = [];
  const nextErrors = row.nextStepErrors ?? 0;
  const nextTimeouts = row.nextStepTimeouts ?? 0;
  if (nextErrors > 0) {
    reasonsEn.push(`${fmtEn(nextErrors)} errors`);
    reasonsPt.push(`${fmtPt(nextErrors)} erros`);
  }
  if (nextTimeouts > 0) {
    reasonsEn.push(`${fmtEn(nextTimeouts)} timeouts`);
    reasonsPt.push(`${fmtPt(nextTimeouts)} timeouts`);
  }
  if (row.nextStepOom) {
    reasonsEn.push("OOM kill");
    reasonsPt.push("OOM kill");
  }
  const suffixEn = reasonsEn.length > 0 ? ` (${reasonsEn.join(", ")})` : "";
  const suffixPt = reasonsPt.length > 0 ? ` (${reasonsPt.join(", ")})` : "";
  return {
    en: `${row.nextStepPassed}/${row.nextStepTotal} at ${fmtEn(row.nextStepRps)} RPS${suffixEn}`,
    pt: `${row.nextStepPassed}/${row.nextStepTotal} em ${fmtPt(row.nextStepRps)} RPS${suffixPt}`,
  };
}

const scEdgeGzip = getScenario("edge_gzip");
const scEdgeBr = getScenario("edge_br");
const scJson = getScenario("json");
const scValidate = getScenario("validate");
const scCompression = getScenario("compression");

const edgeGzipFastify = getRow(scEdgeGzip, "nestjs-fastify");
const edgeGzipOffload = getRow(scEdgeGzip, "nestjx");
const edgeGzipNative = getRow(scEdgeGzip, "nestjx-native");

const edgeBrFastify = getRow(scEdgeBr, "nestjs-fastify");
const edgeBrOffload = getRow(scEdgeBr, "nestjx");
const edgeBrNative = getRow(scEdgeBr, "nestjx-native");

const jsonFastify = getRow(scJson, "nestjs-fastify");
const jsonOffload = getRow(scJson, "nestjx");
const jsonNative = getRow(scJson, "nestjx-native");

const valFastify = getRow(scValidate, "nestjs-fastify");
const valNative = getRow(scValidate, "nestjx-native");

const compFastify = getRow(scCompression, "nestjs-fastify");
const compNative = getRow(scCompression, "nestjx-native");

const benchVersionList = siteData.benchmarks.benchNestjxVersions.join(", ");
const totalCrates = siteData.crates.length;

function toBenchmarkRows(sc: GeneratedScenario): BenchmarkRow[] {
  return sc.rows.map((r) => ({
    adapter: r.adapter as BenchmarkRow["adapter"],
    label: r.label,
    rps: r.rps,
    rpsLabel: `${fmtEn(r.rps)}${r.cap ? "+" : ""}`,
    cap: r.cap,
    p95: r.p95,
    p99: r.p99,
    ram: r.ram,
    cpu: r.cpu,
    nextStepNote: buildNextStepNote(r),
  }));
}

export const UI_COPY = {
  nav: {
    modes: { en: "Dual-Mode", pt: "Dual-Mode" },
    benchmarks: { en: "Benchmarks", pt: "Benchmarks" },
    pipeline: { en: "Edge Pipeline", pt: "Pipeline Edge" },
    cli: { en: "CLI & Crates", pt: "CLI & Crates" },
    cta: { en: "Quickstart", pt: "Quickstart" },
  },
  hero: {
    eyebrow: {
      en: "RUST HTTP & EDGE PLATFORM · DUAL\u2011MODE",
      pt: "PLATAFORMA HTTP & EDGE RUST · DUAL\u2011MODE",
    },
    titleLine1: { en: "Keep NestJS.", pt: "Mantenha o NestJS." },
    titleLine2: {
      en: "Or drop V8 completely.",
      pt: "Ou saia do V8 de vez.",
    },
    subtitle: {
      en: `Accelerate existing NestJS APIs by offloading TLS, HTTP/2, zlib-rs compression, JWT verification, rate limiting, and caching to Rust before V8 — or ship a 100% Rust backend in a ${BINARY_SIZE.mibEn} MiB binary.`,
      pt: `Acelere APIs NestJS existentes movendo TLS, HTTP/2, compressão zlib-rs, JWT, rate limit e cache para o Rust antes do V8 — ou publique um backend 100% Rust em um binário de ${BINARY_SIZE.mibPt} MiB.`,
    },
    primaryCta: { en: "Start with CLI", pt: "Começar com CLI" },
    secondaryCta: { en: "Inspect benchmarks", pt: "Ver benchmarks" },
    proof: [
      { en: "No Express or Fastify fallback", pt: "Sem fallback Express/Fastify" },
      { en: "Auto-synced benchmark JSONs", pt: "JSONs de benchmark sincronizados" },
      { en: "MIT open source", pt: "Open source MIT" },
    ],
  },
  metrics: [
    {
      value: jsonNative.rps,
      decimals: 0,
      suffix: jsonNative.cap ? "+" : "",
      unit: "RPS",
      label: { en: "Native GET /json ceiling", pt: "Teto GET /json nativo" },
      detail: { en: "1 vCPU / 256 MiB · ladder cap", pt: "1 vCPU / 256 MiB · teto da escada" },
    },
    {
      value: jsonNative.ram,
      decimals: 1,
      suffix: "",
      unit: "MiB",
      label: { en: "Peak cgroup memory", pt: "Memória de pico cgroup" },
      detail: {
        en: `${fmtPctLower(jsonNative.ram, jsonFastify.ram)}% less than Fastify (${fmtEn(jsonFastify.ram, 1)} MiB)`,
        pt: `${fmtPctLower(jsonNative.ram, jsonFastify.ram)}% menos que Fastify (${fmtPt(jsonFastify.ram, 1)} MiB)`,
      },
    },
    {
      value: edgeBrOffload.p99,
      decimals: 2,
      suffix: "",
      unit: "ms",
      label: { en: "Offload Brotli p99", pt: "p99 Offload Brotli" },
      detail: {
        en: `vs ${fmtEn(edgeBrFastify.p99, 2)} ms Fastify at ${fmtEn(edgeBrOffload.rps)} RPS`,
        pt: `vs ${fmtPt(edgeBrFastify.p99, 2)} ms Fastify em ${fmtPt(edgeBrOffload.rps)} RPS`,
      },
    },
    {
      value: BINARY_SIZE.mib,
      decimals: 2,
      suffix: "",
      unit: "MiB",
      label: { en: "Release ELF binary", pt: "Binário ELF release" },
      detail: {
        en: `${BINARY_SIZE.bytesFormatted} B · Linux x64 native`,
        pt: `${BINARY_SIZE.bytesFormattedPt} B · Linux x64 nativo`,
      },
    },
  ],
  benchmarks: {
    index: "01",
    eyebrow: {
      en: "VERIFIED COST-EFFICIENCY LADDER",
      pt: "ESCADA DE CUSTO-EFICIÊNCIA VERIFICADA",
    },
    title: {
      en: "Measured on 1 vCPU / 256 MiB.",
      pt: "Medido em 1 vCPU / 256 MiB.",
    },
    subtitle: {
      en: `Open-loop oha inside Docker cgroup v2 (Node ${BENCHMARK_ENV.node}, NestJS ${BENCHMARK_ENV.nestjs}, Rust ${BENCHMARK_ENV.rustc}). 5s warm-up, 30s × 3 reps, zero-error and zero-timeout SLO. Every JSON records workingTreeDirty: false.`,
      pt: `Load open-loop oha em Docker cgroup v2 (Node ${BENCHMARK_ENV.node}, NestJS ${BENCHMARK_ENV.nestjs}, Rust ${BENCHMARK_ENV.rustc}). 5s warmup, 30s × 3 reps, SLO com zero erros e timeouts. Todos os JSONs registram workingTreeDirty: false.`,
    },
    metrics: {
      rps: { en: "Max RPS", pt: "RPS Máx" },
      p99: { en: "p99 (ms)", pt: "p99 (ms)" },
      ram: { en: "Peak RAM", pt: "RAM Pico" },
      cpu: { en: "CPU / 1M", pt: "CPU / 1M" },
    } as Record<BenchmarkMetric, LocalizedText>,
    metricNotes: {
      rps: { en: "Higher is better", pt: "Maior é melhor" },
      p99: { en: "Lower is better · ms", pt: "Menor é melhor · ms" },
      ram: { en: "Lower is better · MiB", pt: "Menor é melhor · MiB" },
      cpu: { en: "Lower is better · s / 1M req", pt: "Menor é melhor · s / 1M req" },
    } as Record<BenchmarkMetric, LocalizedText>,
    honestyToggle: {
      en: "Read methodology, run version & trade-offs",
      pt: "Ver metodologia, versão da coleta e trade-offs",
    },
    honestyBody: {
      en: `Auto-synced from clean benchmark JSONs captured on nestjx ${benchVersionList} (workspace is now ${SITE_VERSION}, commits ${siteData.benchmarks.commitRange}) using zlib-rs with preallocated buffers. On trivial uncompressed GET /json without edge work, nestjx offload trails Fastify (${fmtEn(jsonOffload.rps)} vs ${fmtEn(jsonFastify.rps)} RPS) because every request crosses the Rust/Node-API boundary without offloaded work to amortize it. On edge-offload gzip, nestjx offload also used more peak RAM than Fastify (${fmtEn(edgeGzipOffload.ram, 1)} vs ${fmtEn(edgeGzipFastify.ram, 1)} MiB). Hatched bars denote right-censored ladder caps where 3/3 reps still passed SLO.`,
      pt: `Sincronizado automaticamente dos JSONs limpos coletados no nestjx ${benchVersionList} (workspace agora em ${SITE_VERSION}, commits ${siteData.benchmarks.commitRange}) com zlib-rs e buffers pré-alocados. Em GET /json trivial sem compressão nem edge work, o modo offload fica atrás do Fastify (${fmtPt(jsonOffload.rps)} vs ${fmtPt(jsonFastify.rps)} RPS) porque cada requisição cruza o boundary Rust/Node-API sem trabalho de borda para amortizar o custo. Em edge-offload gzip, o modo offload também usou mais RAM de pico que o Fastify (${fmtPt(edgeGzipOffload.ram, 1)} vs ${fmtPt(edgeGzipFastify.ram, 1)} MiB). Barras hachuradas indicam teto da escada (right-censored) onde 3/3 reps ainda passaram no SLO.`,
    },
    rawLink: { en: "Open raw JSON on GitHub", pt: "Abrir JSON bruto no GitHub" },
    colAdapter: { en: "Adapter", pt: "Adaptador" },
    colRps: { en: "Max SLO RPS", pt: "RPS Máx SLO" },
    colLat: { en: "p95 / p99 (ms)", pt: "p95 / p99 (ms)" },
    colRam: { en: "Peak RAM (MiB)", pt: "RAM Pico (MiB)" },
    colCpu: { en: "CPU (s / 1M)", pt: "CPU (s / 1M)" },
    capHint: { en: "right-censored cap", pt: "teto da escada" },
  },
  pipeline: {
    index: "02",
    eyebrow: {
      en: "ZERO-CROSSING EDGE PIPELINE",
      pt: "PIPELINE EDGE ZERO-CROSSING",
    },
    title: {
      en: "Stop bad traffic before V8 wakes up.",
      pt: "Barre tráfego inválido antes do V8 acordar.",
    },
    subtitle: {
      en: "Pick a request profile and watch how nestjx-http and nestjx-edge execute in registration order, short-circuiting directly in Rust with zero Node-API callbacks.",
      pt: "Escolha um perfil de requisição e veja como nestjx-http e nestjx-edge executam em ordem de registro, encerrando direto no Rust com zero callbacks Node-API.",
    },
    rustZone: { en: "RUST PROCESS · ZERO V8", pt: "PROCESSO RUST · ZERO V8" },
    dispatchZone: {
      en: "DISPATCH & POST-EDGE",
      pt: "DISPATCH & PÓS-EDGE",
    },
    boundaryLabel: { en: "NAPI / V8 BOUNDARY", pt: "FRONTEIRA NAPI / V8" },
    replay: { en: "Replay", pt: "Repetir" },
    headersLabel: {
      en: "Verified headers & Prometheus",
      pt: "Headers verificados e Prometheus",
    },
    v8CounterLabel: { en: "V8 Crossings", pt: "Travessias V8" },
  },
  comparison: {
    index: "03",
    eyebrow: { en: "DECISION MATRIX", pt: "MATRIZ DE DECISÃO" },
    title: {
      en: "Two modes. One Rust engine.",
      pt: "Dois modos. Um único motor Rust.",
    },
    subtitle: {
      en: "Pick the path that fits your team today — without hiding the trade-offs of either mode.",
      pt: "Escolha o caminho que cabe no seu time hoje — sem esconder os trade-offs de nenhum dos modos.",
    },
    offload: {
      tag: "OFFLOAD MODE · nestjx",
      title: {
        en: "Keep your NestJS codebase.",
        pt: "Mantenha sua base NestJS.",
      },
      summary: {
        en: "Drop-in AbstractHttpAdapter preserving controllers, DI, guards, pipes, interceptors, exception filters, and @nestjs/swagger.",
        pt: "AbstractHttpAdapter drop-in preservando controllers, DI, guards, pipes, interceptors, exception filters e @nestjs/swagger.",
      },
      bestForLabel: { en: "Best when", pt: "Ideal quando" },
      bestFor: [
        {
          en: "You already run NestJS in production with edge work (TLS, compression, JWT, rate limit, public cache).",
          pt: "Você já roda NestJS em produção com trabalho de borda (TLS, compressão, JWT, rate limit, cache público).",
        },
        {
          en: `You want ${fmtEn(edgeBrOffload.p99, 2)} ms Brotli p99 (vs ${fmtEn(edgeBrFastify.p99, 2)} ms Fastify) and ${fmtEn(edgeGzipOffload.rps)} RPS gzip without rewriting services.`,
          pt: `Você quer p99 de ${fmtPt(edgeBrOffload.p99, 2)} ms em Brotli (vs ${fmtPt(edgeBrFastify.p99, 2)} ms Fastify) e ${fmtPt(edgeGzipOffload.rps)} RPS em gzip sem reescrever serviços.`,
        },
      ],
      caveatLabel: { en: "Honest trade-off", pt: "Trade-off honesto" },
      caveat: {
        en: `Trivial uncompressed routes cross NAPI on every call (${fmtEn(jsonOffload.rps)} vs ${fmtEn(jsonFastify.rps)} RPS Fastify on GET /json). Stable npm release is pending final macOS/Windows runner checks.`,
        pt: `Rotas triviais sem compressão cruzam o NAPI em toda chamada (${fmtPt(jsonOffload.rps)} vs ${fmtPt(jsonFastify.rps)} RPS Fastify em GET /json). Release estável no npm aguarda verificação final macOS/Windows.`,
      },
    },
    native: {
      tag: "NATIVE MODE · nestjx-native",
      title: {
        en: "Drop V8 completely.",
        pt: "Elimine o V8 de vez.",
      },
      summary: {
        en: "100% pure Rust backend with familiar #[module], #[controller], #[injectable] DI, and OpenAPI 3.1 /docs in a single ELF binary.",
        pt: "Backend 100% Rust puro com #[module], #[controller], DI via #[injectable] e OpenAPI 3.1 em /docs em um único binário ELF.",
      },
      bestForLabel: { en: "Best when", pt: "Ideal quando" },
      bestFor: [
        {
          en: `You are starting a new high-throughput API, gateway, or low-RAM microservice (${fmtEn(jsonNative.ram, 1)} MiB peak).`,
          pt: `Você está começando uma nova API de alta vazão, gateway ou microsserviço de baixa RAM (${fmtPt(jsonNative.ram, 1)} MiB de pico).`,
        },
        {
          en: `You want ${fmtEn(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS GET /json, ${fmtEn(valNative.rps)}${valNative.cap ? "+" : ""} RPS POST /validate, and single-binary deploys (${BINARY_SIZE.mibEn} MiB).`,
          pt: `Você quer ${fmtPt(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS em GET /json, ${fmtPt(valNative.rps)}${valNative.cap ? "+" : ""} RPS em POST /validate e deploy em binário único (${BINARY_SIZE.mibPt} MiB).`,
        },
      ],
      caveatLabel: { en: "Honest trade-off", pt: "Trade-off honesto" },
      caveat: {
        en: "Business logic is written in Rust, not TypeScript — no direct reuse of existing npm libraries inside handlers.",
        pt: "A lógica de negócio é escrita em Rust, não TypeScript — sem reuso direto de libs npm dentro dos handlers.",
      },
    },
  },
  cli: {
    index: "04",
    eyebrow: "nestjx-cli",
    title: {
      en: `Three commands to a ${BINARY_SIZE.mibEn}\u00A0MiB binary.`,
      pt: `Três comandos até um binário de ${BINARY_SIZE.mibPt}\u00A0MiB.`,
    },
    subtitle: {
      en: "Scaffold a standalone pure-Rust app with DI and OpenAPI /docs, rebuild on save, and emit an optimized release binary with exact byte accounting.",
      pt: "Gere um app Rust puro com DI e OpenAPI /docs, recompile ao salvar e gere um binário release otimizado com tamanho exato em bytes.",
    },
    cratesEyebrow: {
      en: "WORKSPACE TOPOLOGY",
      pt: "TOPOLOGIA DO WORKSPACE",
    },
    cratesTitle: {
      en: `${totalCrates} crates. Zero NAPI in the core.`,
      pt: `${totalCrates} crates. Zero NAPI no núcleo.`,
    },
    cratesSubtitle: {
      en: "Auto-synced from crates/*/Cargo.toml. Inspect any crate to trace real dependencies — only nestjx-napi knows Node.js exists.",
      pt: "Sincronizado de crates/*/Cargo.toml. Clique em qualquer crate para ver as dependências reais — só nestjx-napi conhece o Node.js.",
    },
    depsLabel: { en: "Depends on", pt: "Depende de" },
    noDeps: { en: "Zero workspace dependencies", pt: "Zero dependências do workspace" },
  },
  closing: {
    eyebrow: { en: "OPEN SOURCE · COMMUNITY BUILT", pt: "OPEN SOURCE · COMUNITÁRIO" },
    title: {
      en: "Built in Rust.",
      pt: "Feito em Rust.",
    },
    titleLine2: {
      en: "Grounded in real benchmarks.",
      pt: "Provado em benchmarks reais.",
    },
    subtitle: {
      en: "Inspect the source, run the cost-efficiency harness on your own hardware, or scaffold your first native service.",
      pt: "Inspecione o código, rode a suíte de custo-eficiência no seu hardware ou crie seu primeiro serviço nativo.",
    },
    github: { en: "Explore on GitHub", pt: "Explorar no GitHub" },
    arch: { en: "Architecture docs", pt: "Docs de arquitetura" },
    disclaimer: {
      en: "Independent, community-built Rust HTTP & backend platform. Not officially affiliated with NestJS.",
      pt: "Plataforma HTTP e backend em Rust independente e comunitária. Sem afiliação oficial com o NestJS.",
    },
  },
  common: {
    copy: { en: "Copy", pt: "Copiar" },
    copied: { en: "Copied", pt: "Copiado" },
    toastCopied: { en: "Copied to clipboard", pt: "Copiado para a área de transferência" },
    examples: { en: "Examples", pt: "Exemplos" },
    benchJsons: { en: "Benchmark JSONs", pt: "JSONs de Benchmark" },
    perfAnalysis: { en: "Performance notes", pt: "Notas de performance" },
  },
};

export const CODE_TABS: Record<CodeMode, CodeTabData> = {
  offload: {
    id: "offload",
    filename: "src/main.ts",
    badge: "Offload",
    languageLabel: "TypeScript",
    caption: {
      en: "Real RustAdapter API · TLS, zlib-rs, JWT, rate limit & cache before V8",
      pt: "API real do RustAdapter · TLS, zlib-rs, JWT, rate limit e cache antes do V8",
    },
    metric: {
      en: `${fmtEn(edgeGzipOffload.rps)} RPS gzip · ${fmtEn(edgeBrOffload.p99, 2)} ms p99 br`,
      pt: `${fmtPt(edgeGzipOffload.rps)} RPS gzip · ${fmtPt(edgeBrOffload.p99, 2)} ms p99 br`,
    },
    raw: `import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from 'nestjx'
import { AppModule } from './app.module.js'

const adapter = new RustAdapter({
  compression: { encodings: ['gzip', 'br'], level: 5 },
  edge: {
    jwt: {
      algorithm: 'HS256',
      key: process.env.AUTH_SECRET!,
      issuer: 'example',
      audience: 'api',
    },
    rateLimit: { capacity: 100, refillPerSecond: 20 },
    cache: { maxBytes: 8 * 1024 * 1024 },
  },
})

const app = await NestFactory.create(AppModule, adapter)
app.enableShutdownHooks()
await app.listen(3000, '127.0.0.1')`,
    lines: [
      [
        { cls: "tok-kw", text: "import" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-str", text: "'reflect-metadata'" },
      ],
      [
        { cls: "tok-kw", text: "import" },
        { cls: "tok-plain", text: " { " },
        { cls: "tok-ty", text: "NestFactory" },
        { cls: "tok-plain", text: " } " },
        { cls: "tok-kw", text: "from" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-str", text: "'@nestjs/core'" },
      ],
      [
        { cls: "tok-kw", text: "import" },
        { cls: "tok-plain", text: " { " },
        { cls: "tok-ty", text: "RustAdapter" },
        { cls: "tok-plain", text: " } " },
        { cls: "tok-kw", text: "from" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-str", text: "'nestjx'" },
      ],
      [
        { cls: "tok-kw", text: "import" },
        { cls: "tok-plain", text: " { " },
        { cls: "tok-ty", text: "AppModule" },
        { cls: "tok-plain", text: " } " },
        { cls: "tok-kw", text: "from" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-str", text: "'./app.module.js'" },
      ],
      [],
      [
        { cls: "tok-kw", text: "const" },
        { cls: "tok-plain", text: " adapter " },
        { cls: "tok-op", text: "=" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-kw", text: "new" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "RustAdapter" },
        { cls: "tok-plain", text: "({" },
      ],
      [
        { cls: "tok-plain", text: "  compression: { encodings: [" },
        { cls: "tok-str", text: "'gzip'" },
        { cls: "tok-plain", text: ", " },
        { cls: "tok-str", text: "'br'" },
        { cls: "tok-plain", text: "], level: " },
        { cls: "tok-num", text: "5" },
        { cls: "tok-plain", text: " }," },
      ],
      [{ cls: "tok-plain", text: "  edge: {" }],
      [{ cls: "tok-plain", text: "    jwt: {" }],
      [
        { cls: "tok-plain", text: "      algorithm: " },
        { cls: "tok-str", text: "'HS256'" },
        { cls: "tok-plain", text: "," },
      ],
      [{ cls: "tok-plain", text: "      key: process.env.AUTH_SECRET!," }],
      [
        { cls: "tok-plain", text: "      issuer: " },
        { cls: "tok-str", text: "'example'" },
        { cls: "tok-plain", text: ", audience: " },
        { cls: "tok-str", text: "'api'" },
        { cls: "tok-plain", text: "," },
      ],
      [{ cls: "tok-plain", text: "    }," }],
      [
        { cls: "tok-plain", text: "    rateLimit: { capacity: " },
        { cls: "tok-num", text: "100" },
        { cls: "tok-plain", text: ", refillPerSecond: " },
        { cls: "tok-num", text: "20" },
        { cls: "tok-plain", text: " }," },
      ],
      [
        { cls: "tok-plain", text: "    cache: { maxBytes: " },
        { cls: "tok-num", text: "8" },
        { cls: "tok-op", text: " * " },
        { cls: "tok-num", text: "1024" },
        { cls: "tok-op", text: " * " },
        { cls: "tok-num", text: "1024" },
        { cls: "tok-plain", text: " }," },
      ],
      [{ cls: "tok-plain", text: "  }," }],
      [{ cls: "tok-plain", text: "})" }],
      [],
      [
        { cls: "tok-kw", text: "const" },
        { cls: "tok-plain", text: " app " },
        { cls: "tok-op", text: "=" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-kw", text: "await" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "NestFactory" },
        { cls: "tok-plain", text: "." },
        { cls: "tok-fn", text: "create" },
        { cls: "tok-plain", text: "(AppModule, adapter)" },
      ],
      [
        { cls: "tok-plain", text: "app." },
        { cls: "tok-fn", text: "enableShutdownHooks" },
        { cls: "tok-plain", text: "()" },
      ],
      [
        { cls: "tok-kw", text: "await" },
        { cls: "tok-plain", text: " app." },
        { cls: "tok-fn", text: "listen" },
        { cls: "tok-plain", text: "(" },
        { cls: "tok-num", text: "3000" },
        { cls: "tok-plain", text: ", " },
        { cls: "tok-str", text: "'127.0.0.1'" },
        { cls: "tok-plain", text: ")" },
      ],
    ],
  },
  native: {
    id: "native",
    filename: "src/lib.rs",
    badge: "Native",
    languageLabel: "Rust",
    caption: {
      en: "Real nestjx_native API · Typed Arc<T> DI & OpenAPI 3.1 /docs",
      pt: "API real do nestjx_native · DI tipada Arc<T> e OpenAPI 3.1 /docs",
    },
    metric: {
      en: `${fmtEn(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS · ${fmtEn(jsonNative.ram, 1)} MiB RAM · ${BINARY_SIZE.mibEn} MiB ELF`,
      pt: `${fmtPt(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS · ${fmtPt(jsonNative.ram, 1)} MiB RAM · ${BINARY_SIZE.mibPt} MiB ELF`,
    },
    raw: `use nestjx_native::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, OpenApiSchema)]
pub struct Greeting { pub msg: String }

#[injectable]
pub struct AppService;

#[injectable]
pub struct AppController {
    service: Arc<AppService>,
}

#[controller]
impl AppController {
    #[get("/")]
    #[openapi(response = Greeting)]
    pub fn index(&self) -> Json<Greeting> {
        Json(Greeting { msg: "Hello native!".into() })
    }
}

#[module(providers = [AppService],
         controllers = [AppController])]
pub struct AppModule;`,
    lines: [
      [
        { cls: "tok-kw", text: "use" },
        { cls: "tok-plain", text: " nestjx_native::prelude::*;" },
      ],
      [
        { cls: "tok-kw", text: "use" },
        { cls: "tok-plain", text: " serde::{" },
        { cls: "tok-ty", text: "Deserialize" },
        { cls: "tok-plain", text: ", " },
        { cls: "tok-ty", text: "Serialize" },
        { cls: "tok-plain", text: "};" },
      ],
      [],
      [{ cls: "tok-attr", text: "#[derive(Serialize, Deserialize, OpenApiSchema)]" }],
      [
        { cls: "tok-kw", text: "pub struct" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "Greeting" },
        { cls: "tok-plain", text: " { " },
        { cls: "tok-kw", text: "pub" },
        { cls: "tok-plain", text: " msg: " },
        { cls: "tok-ty", text: "String" },
        { cls: "tok-plain", text: " }" },
      ],
      [],
      [{ cls: "tok-attr", text: "#[injectable]" }],
      [
        { cls: "tok-kw", text: "pub struct" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "AppService" },
        { cls: "tok-plain", text: ";" },
      ],
      [],
      [{ cls: "tok-attr", text: "#[injectable]" }],
      [
        { cls: "tok-kw", text: "pub struct" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "AppController" },
        { cls: "tok-plain", text: " {" },
      ],
      [
        { cls: "tok-plain", text: "    service: " },
        { cls: "tok-ty", text: "Arc" },
        { cls: "tok-plain", text: "<" },
        { cls: "tok-ty", text: "AppService" },
        { cls: "tok-plain", text: ">," },
      ],
      [{ cls: "tok-plain", text: "}" }],
      [],
      [{ cls: "tok-attr", text: "#[controller]" }],
      [
        { cls: "tok-kw", text: "impl" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "AppController" },
        { cls: "tok-plain", text: " {" },
      ],
      [{ cls: "tok-plain", text: "    " }, { cls: "tok-attr", text: '#[get("/")]' }],
      [
        { cls: "tok-plain", text: "    " },
        { cls: "tok-attr", text: "#[openapi(response = Greeting)]" },
      ],
      [
        { cls: "tok-plain", text: "    " },
        { cls: "tok-kw", text: "pub fn" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-fn", text: "index" },
        { cls: "tok-plain", text: "(&self) -> " },
        { cls: "tok-ty", text: "Json" },
        { cls: "tok-plain", text: "<" },
        { cls: "tok-ty", text: "Greeting" },
        { cls: "tok-plain", text: "> {" },
      ],
      [
        { cls: "tok-plain", text: "        " },
        { cls: "tok-ty", text: "Json" },
        { cls: "tok-plain", text: "(" },
        { cls: "tok-ty", text: "Greeting" },
        { cls: "tok-plain", text: " { msg: " },
        { cls: "tok-str", text: '"Hello native!"' },
        { cls: "tok-plain", text: "." },
        { cls: "tok-fn", text: "into" },
        { cls: "tok-plain", text: "() })" },
      ],
      [{ cls: "tok-plain", text: "    }" }],
      [{ cls: "tok-plain", text: "}" }],
      [],
      [{ cls: "tok-attr", text: "#[module(providers = [AppService]," }],
      [{ cls: "tok-attr", text: "         controllers = [AppController])]" }],
      [
        { cls: "tok-kw", text: "pub struct" },
        { cls: "tok-plain", text: " " },
        { cls: "tok-ty", text: "AppModule" },
        { cls: "tok-plain", text: ";" },
      ],
    ],
  },
};

export const BENCHMARKS: BenchmarkScenario[] = [
  {
    id: "edge_gzip",
    shortLabel: { en: "Edge · gzip L5", pt: "Edge · gzip L5" },
    title: {
      en: "Edge-Offload (gzip level 5)",
      pt: "Edge-Offload (gzip nível 5)",
    },
    sourceFile: scEdgeGzip.sourceFile,
    sourceUrl: scEdgeGzip.sourceUrl,
    commit: scEdgeGzip.commit,
    ladder: scEdgeGzip.ladderLabel,
    callout: {
      en: `Native hits ${fmtEn(edgeGzipNative.rps)}${edgeGzipNative.cap ? "+" : ""} RPS (${fmtRatio(edgeGzipNative.rps, edgeGzipFastify.rps, "en")}×${edgeGzipNative.cap ? "+" : ""} Fastify, ${fmtRatio(edgeGzipFastify.p99, edgeGzipNative.p99, "en")}× lower p99, −${fmtPctLower(edgeGzipNative.cpu, edgeGzipFastify.cpu)}% CPU).`,
      pt: `Native bate ${fmtPt(edgeGzipNative.rps)}${edgeGzipNative.cap ? "+" : ""} RPS (${fmtRatio(edgeGzipNative.rps, edgeGzipFastify.rps, "pt")}×${edgeGzipNative.cap ? "+" : ""} Fastify, p99 ${fmtRatio(edgeGzipFastify.p99, edgeGzipNative.p99, "pt")}× menor, −${fmtPctLower(edgeGzipNative.cpu, edgeGzipFastify.cpu)}% CPU).`,
    },
    footnote: {
      en: `25,122 B JSON catalog with gzip L5, rate limit, 80% HS256 JWT (/catalog), 20% cache hits (/public). ${scEdgeGzip.samplesPassed}/${scEdgeGzip.samplesTotal} load samples passed SLO.`,
      pt: `Catálogo JSON de 25.122 B com gzip L5, rate limit, 80% JWT HS256 (/catalog), 20% cache hit (/public). ${scEdgeGzip.samplesPassed}/${scEdgeGzip.samplesTotal} amostras passaram no SLO.`,
    },
    caveat:
      edgeGzipOffload.ram > edgeGzipFastify.ram
        ? {
            en: `Peak RAM on nestjx offload (${fmtEn(edgeGzipOffload.ram, 1)} MiB) was higher than Fastify (${fmtEn(edgeGzipFastify.ram, 1)} MiB) at their respective ceilings (${fmtEn(edgeGzipOffload.rps)} vs ${fmtEn(edgeGzipFastify.rps)} RPS).`,
            pt: `RAM de pico no nestjx offload (${fmtPt(edgeGzipOffload.ram, 1)} MiB) foi maior que no Fastify (${fmtPt(edgeGzipFastify.ram, 1)} MiB) nos respectivos tetos (${fmtPt(edgeGzipOffload.rps)} vs ${fmtPt(edgeGzipFastify.rps)} RPS).`,
          }
        : undefined,
    rows: toBenchmarkRows(scEdgeGzip),
  },
  {
    id: "edge_br",
    shortLabel: { en: "Edge · Brotli L5", pt: "Edge · Brotli L5" },
    title: {
      en: "Edge-Offload (Brotli level 5)",
      pt: "Edge-Offload (Brotli nível 5)",
    },
    sourceFile: scEdgeBr.sourceFile,
    sourceUrl: scEdgeBr.sourceUrl,
    commit: scEdgeBr.commit,
    ladder: scEdgeBr.ladderLabel,
    callout: {
      en: `Native hits ${fmtEn(edgeBrNative.rps)}${edgeBrNative.cap ? "+" : ""} RPS (${fmtRatio(edgeBrNative.rps, edgeBrFastify.rps, "en")}× Fastify) in ${fmtEn(edgeBrNative.ram, 1)} MiB RAM. Offload cuts p99 by ${fmtRatio(edgeBrFastify.p99, edgeBrOffload.p99, "en")}× (${fmtEn(edgeBrOffload.p99, 2)} vs ${fmtEn(edgeBrFastify.p99, 2)} ms).`,
      pt: `Native bate ${fmtPt(edgeBrNative.rps)}${edgeBrNative.cap ? "+" : ""} RPS (${fmtRatio(edgeBrNative.rps, edgeBrFastify.rps, "pt")}× Fastify) em ${fmtPt(edgeBrNative.ram, 1)} MiB RAM. Offload reduz o p99 em ${fmtRatio(edgeBrFastify.p99, edgeBrOffload.p99, "pt")}× (${fmtPt(edgeBrOffload.p99, 2)} vs ${fmtPt(edgeBrFastify.p99, 2)} ms).`,
    },
    footnote: {
      en: `Same 25,122 B JSON catalog with Brotli L5 (1,704 B across all four stacks), rate limit, 80% HS256 JWT, 20% cache hits. ${scEdgeBr.samplesPassed}/${scEdgeBr.samplesTotal} samples passed SLO.`,
      pt: `Mesmo catálogo JSON de 25.122 B com Brotli L5 (1.704 B nas 4 stacks), rate limit, 80% JWT HS256, 20% cache hit. ${scEdgeBr.samplesPassed}/${scEdgeBr.samplesTotal} amostras passaram no SLO.`,
    },
    rows: toBenchmarkRows(scEdgeBr),
  },
  {
    id: "json",
    shortLabel: { en: "GET /json", pt: "GET /json" },
    title: {
      en: "Uncompressed GET /json (19 B)",
      pt: "GET /json sem compressão (19 B)",
    },
    sourceFile: scJson.sourceFile,
    sourceUrl: scJson.sourceUrl,
    commit: scJson.commit,
    ladder: scJson.ladderLabel,
    callout: {
      en: `Native hits ${fmtEn(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS (${fmtRatio(jsonNative.rps, jsonFastify.rps, "en")}×${jsonNative.cap ? "+" : ""} Fastify) using ${fmtPctLower(jsonNative.ram, jsonFastify.ram)}% less RAM (${fmtEn(jsonNative.ram, 1)} vs ${fmtEn(jsonFastify.ram, 1)} MiB) and ${fmtPctLower(jsonNative.cpu, jsonFastify.cpu)}% less CPU.`,
      pt: `Native atinge ${fmtPt(jsonNative.rps)}${jsonNative.cap ? "+" : ""} RPS (${fmtRatio(jsonNative.rps, jsonFastify.rps, "pt")}×${jsonNative.cap ? "+" : ""} Fastify) com ${fmtPctLower(jsonNative.ram, jsonFastify.ram)}% menos RAM (${fmtPt(jsonNative.ram, 1)} vs ${fmtPt(jsonFastify.ram, 1)} MiB) e ${fmtPctLower(jsonNative.cpu, jsonFastify.cpu)}% menos CPU.`,
    },
    footnote: {
      en: `Trivial 19 B JSON response with zero JWT, rate limiting, caching, or compression. ${scJson.samplesPassed}/${scJson.samplesTotal} load samples passed SLO.`,
      pt: `Resposta JSON trivial de 19 B sem JWT, rate limit, cache ou compressão. ${scJson.samplesPassed}/${scJson.samplesTotal} amostras passaram no SLO.`,
    },
    caveat:
      jsonOffload.rps < jsonFastify.rps
        ? {
            en: `Honest caveat: with no edge work to amortize NAPI crossings, nestjx offload sustained ${fmtEn(jsonOffload.rps)} RPS vs Fastify's ${fmtEn(jsonFastify.rps)} RPS.`,
            pt: `Ressalva honesta: sem trabalho de borda para amortizar o NAPI, nestjx offload sustentou ${fmtPt(jsonOffload.rps)} RPS vs ${fmtPt(jsonFastify.rps)} do Fastify.`,
          }
        : undefined,
    rows: toBenchmarkRows(scJson),
  },
  {
    id: "validate",
    shortLabel: { en: "POST /validate", pt: "POST /validate" },
    title: {
      en: "POST /validate (JSON Schema)",
      pt: "POST /validate (JSON Schema)",
    },
    sourceFile: scValidate.sourceFile,
    sourceUrl: scValidate.sourceUrl,
    commit: scValidate.commit,
    ladder: scValidate.ladderLabel,
    callout: {
      en: `Native delivers ${fmtEn(valNative.rps)}${valNative.cap ? "+" : ""} RPS (${fmtRatio(valNative.rps, valFastify.rps, "en")}×${valNative.cap ? "+" : ""} Fastify) with ${fmtPctLower(valNative.ram, valFastify.ram)}% less RAM (${fmtEn(valNative.ram, 1)} vs ${fmtEn(valFastify.ram, 1)} MiB) and ${fmtPctLower(valNative.cpu, valFastify.cpu)}% less CPU.`,
      pt: `Native entrega ${fmtPt(valNative.rps)}${valNative.cap ? "+" : ""} RPS (${fmtRatio(valNative.rps, valFastify.rps, "pt")}×${valNative.cap ? "+" : ""} Fastify) com ${fmtPctLower(valNative.ram, valFastify.ram)}% menos RAM (${fmtPt(valNative.ram, 1)} vs ${fmtPt(valFastify.ram, 1)} MiB) e ${fmtPctLower(valNative.cpu, valFastify.cpu)}% menos CPU.`,
    },
    footnote: {
      en: `POST JSON body deserialization and schema validation. ${scValidate.samplesPassed}/${scValidate.samplesTotal} load samples passed SLO.`,
      pt: `Deserialização de body JSON e validação de schema. ${scValidate.samplesPassed}/${scValidate.samplesTotal} amostras passaram no SLO.`,
    },
    rows: toBenchmarkRows(scValidate),
  },
  {
    id: "compression",
    shortLabel: { en: "gzip L5", pt: "gzip L5" },
    title: {
      en: "Pure Compression (gzip level 5)",
      pt: "Compressão Pura (gzip nível 5)",
    },
    sourceFile: scCompression.sourceFile,
    sourceUrl: scCompression.sourceUrl,
    commit: scCompression.commit,
    ladder: scCompression.ladderLabel,
    callout: {
      en: `Native hits ${fmtEn(compNative.rps)}${compNative.cap ? "+" : ""} RPS (${fmtRatio(compNative.rps, compFastify.rps, "en")}×${compNative.cap ? "+" : ""} Fastify), ${fmtRatio(compFastify.p99, compNative.p99, "en")}× lower p99 (${fmtEn(compNative.p99, 2)} vs ${fmtEn(compFastify.p99, 2)} ms), and ${fmtPctLower(compNative.cpu, compFastify.cpu)}% less CPU via zlib-rs.`,
      pt: `Native atinge ${fmtPt(compNative.rps)}${compNative.cap ? "+" : ""} RPS (${fmtRatio(compNative.rps, compFastify.rps, "pt")}×${compNative.cap ? "+" : ""} Fastify), p99 ${fmtRatio(compFastify.p99, compNative.p99, "pt")}× menor (${fmtPt(compNative.p99, 2)} vs ${fmtPt(compFastify.p99, 2)} ms) e ${fmtPctLower(compNative.cpu, compFastify.cpu)}% menos CPU via zlib-rs.`,
    },
    footnote: {
      en: `gzip level 5 using Rust zlib-rs with preallocated compression buffers. ${scCompression.samplesPassed}/${scCompression.samplesTotal} load samples passed SLO.`,
      pt: `gzip nível 5 via Rust zlib-rs com buffers pré-alocados. ${scCompression.samplesPassed}/${scCompression.samplesTotal} amostras passaram no SLO.`,
    },
    rows: toBenchmarkRows(scCompression),
  },
];

export const PIPELINE_NODES: PipelineNodeDef[] = [
  {
    id: "ingress",
    index: "01",
    crate: "nestjx-http",
    title: "Ingress",
    detail: { en: "TLS, Request ID, strip spoofed claims", pt: "TLS, Request ID, remove claims falsas" },
    side: "rust",
  },
  {
    id: "ratelimit",
    index: "02",
    crate: "nestjx-edge",
    title: "RateLimit",
    detail: { en: "DashMap token bucket", pt: "Token bucket em DashMap" },
    side: "rust",
  },
  {
    id: "jwt",
    index: "03",
    crate: "nestjx-edge",
    title: "JwtAuth",
    detail: { en: "HS256 · RS256 · EdDSA", pt: "HS256 · RS256 · EdDSA" },
    side: "rust",
  },
  {
    id: "cache",
    index: "04",
    crate: "nestjx-edge",
    title: "Cache",
    detail: { en: "Bounded FIFO TTL GET/HEAD", pt: "TTL FIFO limitado GET/HEAD" },
    side: "rust",
  },
  {
    id: "handler",
    index: "05",
    crate: "Dispatch",
    title: "Handler",
    detail: { en: "NestJS (NAPI) or Native Rust", pt: "NestJS (NAPI) ou Rust nativo" },
    side: "dispatch",
  },
  {
    id: "compress",
    index: "06",
    crate: "Post-Edge",
    title: "zlib-rs",
    detail: { en: "gzip / br / zstd + Prometheus", pt: "gzip / br / zstd + Prometheus" },
    side: "dispatch",
  },
];

export const PIPELINE_SCENARIOS: PipelineScenario[] = [
  {
    id: "rate_limit",
    pill: { en: "Rate Limit (429)", pt: "Rate Limit (429)" },
    statusCode: "429",
    statusLabel: "Too Many Requests",
    tone: "verdigris",
    v8Crossings: 0,
    v8Badge: { en: "Short-circuited in Rust", pt: "Encerrado no Rust" },
    shortCircuitNode: "ratelimit",
    activeNodes: ["ingress"],
    skippedNodes: ["jwt", "cache", "handler", "compress"],
    travelStopIndex: 1,
    requestSample: "GET /api/catalog · burst > capacity",
    explanation: {
      en: "RateLimitLayer depletes its startup-registered DashMap bucket and replies 429 before JWT decoding, body collection, or any Node.js callback scheduling.",
      pt: "RateLimitLayer esgota o bucket registrado no startup e devolve 429 antes de validar JWT, ler o body ou agendar qualquer callback no Node.js.",
    },
    headers: ["x-ratelimit-remaining: 0", "retry-after: 1"],
    metricLine: 'nestjx_edge_short_circuit_total{layer="rate_limit"} +1',
  },
  {
    id: "bad_jwt",
    pill: { en: "Invalid JWT (401)", pt: "JWT Inválido (401)" },
    statusCode: "401",
    statusLabel: "Unauthorized",
    tone: "verdigris",
    v8Crossings: 0,
    v8Badge: { en: "Short-circuited in Rust", pt: "Encerrado no Rust" },
    shortCircuitNode: "jwt",
    activeNodes: ["ingress", "ratelimit"],
    skippedNodes: ["cache", "handler", "compress"],
    travelStopIndex: 2,
    requestSample: "GET /api/catalog · forged Bearer token",
    explanation: {
      en: "JwtAuthLayer unconditionally strips incoming x-nestjx-auth-claims, rejects invalid HS256/RS256/EdDSA tokens (with exp/iss/aud/nbf checks), and returns 401 without touching V8.",
      pt: "JwtAuthLayer remove qualquer x-nestjx-auth-claims vindo do cliente, rejeita tokens HS256/RS256/EdDSA inválidos (exp/iss/aud/nbf) e devolve 401 sem tocar no V8.",
    },
    headers: ["www-authenticate: Bearer", "x-nestjx-auth-claims: <stripped>"],
    metricLine: 'nestjx_edge_short_circuit_total{layer="jwt"} +1',
  },
  {
    id: "cache_hit",
    pill: { en: "Cache HIT (200)", pt: "Cache HIT (200)" },
    statusCode: "200",
    statusLabel: "OK · Cache HIT",
    tone: "verdigris",
    v8Crossings: 0,
    v8Badge: { en: "Served straight from DashMap", pt: "Servido direto do DashMap" },
    shortCircuitNode: "cache",
    activeNodes: ["ingress", "ratelimit", "jwt"],
    skippedNodes: ["handler", "compress"],
    travelStopIndex: 3,
    requestSample: "GET /public · Accept-Encoding: br",
    explanation: {
      en: "ResponseCacheLayer matches method + host + path/query + accept-encoding inside bounded FIFO memory. The pre-encoded bytes return straight from Rust.",
      pt: "ResponseCacheLayer encontra método + host + path/query + accept-encoding na memória FIFO limitada. Os bytes voltam direto do Rust.",
    },
    headers: ["x-nestjx-cache: HIT", "content-encoding: br"],
    metricLine: 'nestjx_edge_short_circuit_total{layer="cache"} +1',
  },
  {
    id: "full_pass",
    pill: { en: "Authenticated (200)", pt: "Autenticada (200)" },
    statusCode: "200",
    statusLabel: "OK · Dispatched",
    tone: "rust",
    v8Crossings: 1,
    v8Badge: {
      en: "1 NAPI hop (or 0 in Native mode)",
      pt: "1 salto NAPI (ou 0 no modo Native)",
    },
    shortCircuitNode: null,
    activeNodes: ["ingress", "ratelimit", "jwt", "cache", "handler", "compress"],
    skippedNodes: [],
    travelStopIndex: 5,
    requestSample: "GET /api/catalog · valid Bearer JWT",
    explanation: {
      en: "Verified base64url claims are injected into trusted x-nestjx-auth-claims, dispatched to your NestJS controller (or pure-Rust handler), compressed with zlib-rs/Brotli, and recorded in Prometheus.",
      pt: "Claims base64url verificadas seguem em x-nestjx-auth-claims até o controller NestJS (ou handler Rust puro), são comprimidas via zlib-rs/Brotli e registradas no Prometheus.",
    },
    headers: [
      "x-nestjx-rate-remaining: 99",
      "x-nestjx-auth-claims: <base64url>",
      "content-encoding: gzip",
    ],
    metricLine: 'nestjx_http_responses_total{status="2xx"} +1',
  },
];

export const CLI_COMMANDS: Record<
  CliCommandId,
  { cmd: string; lines: { text: string; tone?: "prompt" | "ok" | "accent" | "muted" }[] }
> = {
  new: {
    cmd: "nestjx new my-api",
    lines: [
      { text: "$ nestjx new my-api", tone: "prompt" },
      { text: "Created NestJX native app `my-api` at ./my-api", tone: "ok" },
      { text: "  cd my-api", tone: "muted" },
      { text: "  cargo test", tone: "muted" },
      { text: "  nestjx dev", tone: "muted" },
    ],
  },
  dev: {
    cmd: "nestjx dev",
    lines: [
      { text: "$ nestjx dev", tone: "prompt" },
      { text: "[nestjx dev] watching ./my-api (poll: 200ms)", tone: "muted" },
      { text: "[nestjx dev] started target/debug/my-api (pid 48120)", tone: "accent" },
      { text: "Listening on http://127.0.0.1:3000", tone: "ok" },
      { text: "OpenAPI docs available at http://127.0.0.1:3000/docs", tone: "muted" },
    ],
  },
  build: {
    cmd: "nestjx build",
    lines: [
      { text: "$ nestjx build", tone: "prompt" },
      { text: `Binary: ${BINARY_SIZE.path}`, tone: "ok" },
      { text: BINARY_SIZE.cliSizeLine, tone: "accent" },
    ],
  },
};

const CRATE_METADATA: Record<
  string,
  Omit<CrateDef, "id" | "deps">
> = {
  "nestjx-core": {
    plane: "foundation",
    summary: {
      en: "Shared HTTP types, bounded Limits, RouteMeta, RequestIdConfig, and atomic Prometheus Metrics.",
      pt: "Tipos HTTP compartilhados, Limits limitados, RouteMeta, RequestIdConfig e métricas Prometheus atômicas.",
    },
    keyTypes: "HttpRequest, Limits, RouteMeta, Metrics",
  },
  "nestjx-router": {
    plane: "foundation",
    summary: {
      en: "One Matchit radix tree per HTTP method with route policy metadata.",
      pt: "Uma árvore radix Matchit por método HTTP com metadados de política de rota.",
    },
    keyTypes: "Router, RouteMatch",
  },
  "nestjx-edge": {
    plane: "edge",
    summary: {
      en: "Composable zero-crossing middleware pipeline: token-bucket rate limit, JWT verification, and FIFO TTL cache.",
      pt: "Pipeline composable zero-crossing: rate limit token-bucket, validação JWT e cache TTL FIFO.",
    },
    keyTypes: "EdgePipeline, RateLimitLayer, JwtAuthLayer, ResponseCacheLayer",
  },
  "nestjx-http": {
    plane: "edge",
    summary: {
      en: "Tokio listener, Hyper HTTP/1.1 & HTTP/2, rustls TLS/ALPN, streaming channels, and zlib-rs/br/zstd compression.",
      pt: "Listener Tokio, Hyper HTTP/1.1 e HTTP/2, rustls TLS/ALPN, canais de stream e compressão zlib-rs/br/zstd.",
    },
    keyTypes: "Server, TlsConfig, Compression",
  },
  "nestjx-di": {
    plane: "native",
    summary: {
      en: "Typed Arc<T> dependency injection container and module registration graph.",
      pt: "Container tipado de injeção de dependências Arc<T> e grafo de módulos.",
    },
    keyTypes: "AppContainer, ContainerBuilder, Injectable, Module",
  },
  "nestjx-macros": {
    plane: "native",
    summary: {
      en: "Procedural macros providing NestJS-style ergonomics in pure Rust.",
      pt: "Macros procedurais trazendo ergonomia estilo NestJS para Rust puro.",
    },
    keyTypes: "#[module], #[controller], #[injectable], #[get], #[openapi]",
  },
  "nestjx-native": {
    plane: "native",
    summary: {
      en: "Pure-Rust runtime unifying HTTP, Edge, DI, extractors, validation, and OpenAPI 3.1 /docs.",
      pt: "Runtime Rust puro unindo HTTP, Edge, DI, extratores, validação e OpenAPI 3.1 em /docs.",
    },
    keyTypes: "NestJxApp, RunningApp, OpenApiConfig, Json, Path, Query",
  },
  "nestjx-cli": {
    plane: "native",
    summary: {
      en: "Standalone `nestjx` binary for scaffolding (`new`), watch rebuilds (`dev`), and release artifacts (`build`).",
      pt: "Binário `nestjx` para scaffolding (`new`), rebuild em watch (`dev`) e build release (`build`).",
    },
    keyTypes: "bin: nestjx (new | dev | build)",
  },
  "nestjx-napi": {
    plane: "bridge",
    summary: {
      en: "Isolated NAPI-RS bridge exchanging owned data with Node.js via bounded thread-safe callbacks.",
      pt: "Ponte NAPI-RS isolada trocando dados owned com Node.js via callbacks thread-safe limitados.",
    },
    keyTypes: "createServer, RunningServer, RuntimeMetrics",
  },
};

const CRATE_ORDER = Object.keys(CRATE_METADATA);

// Automatically synced from crates/*/Cargo.toml; new crates appear cleanly even before metadata is added.
export const CRATES: CrateDef[] = [...siteData.crates]
  .sort((a, b) => {
    const ai = CRATE_ORDER.indexOf(a.id);
    const bi = CRATE_ORDER.indexOf(b.id);
    if (ai === -1 && bi === -1) return a.id.localeCompare(b.id);
    if (ai === -1) return 1;
    if (bi === -1) return -1;
    return ai - bi;
  })
  .map((c) => {
    const meta = CRATE_METADATA[c.id] ?? {
      plane: "foundation" as const,
      summary: {
        en: "Workspace crate auto-discovered from crates/*/Cargo.toml.",
        pt: "Crate do workspace descoberto automaticamente em crates/*/Cargo.toml.",
      },
      keyTypes: c.id,
    };
    return {
      id: c.id,
      plane: meta.plane,
      summary: meta.summary,
      keyTypes: meta.keyTypes,
      deps: c.deps,
    };
  });
