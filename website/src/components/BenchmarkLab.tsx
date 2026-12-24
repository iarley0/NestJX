import { ChevronDown, ExternalLink, Info } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useMemo, useState } from "react";
import {
  BENCHMARKS,
  type BenchmarkMetric,
  type BenchmarkScenarioId,
  type Lang,
  UI_COPY,
} from "@/data/content";
import {
  EASE_OUT,
  SPRING_INDICATOR,
  T_BAR,
  VIEWPORT_ONCE,
} from "@/lib/motion";
import { cn } from "@/lib/utils";

interface BenchmarkLabProps {
  lang: Lang;
}

const METRICS: BenchmarkMetric[] = ["rps", "p99", "ram", "cpu"];

const BAR_COLORS: Record<string, string> = {
  "nestjs-express": "bg-[#3A3A43]",
  "nestjs-fastify": "bg-[#5D5C68]",
  nestjx: "bg-[#B86A35]",
  "nestjx-native": "bg-[#F26522]",
};

const LABEL_COLORS: Record<string, string> = {
  "nestjs-express": "text-[#9B9AA2]",
  "nestjs-fastify": "text-[#C5C4CC]",
  nestjx: "text-[#F0B27A]",
  "nestjx-native": "text-[#F4F3EF]",
};

function formatMetricValue(
  metric: BenchmarkMetric,
  value: number,
  rpsLabel: string,
  cap: boolean | undefined,
  lang: Lang,
): string {
  const numFmt = new Intl.NumberFormat(lang === "pt" ? "pt-BR" : "en-US", {
    minimumFractionDigits: metric === "p99" ? 2 : 1,
    maximumFractionDigits: metric === "p99" ? 2 : 1,
  });
  if (metric === "rps") return cap ? `${rpsLabel}` : rpsLabel;
  if (metric === "p99") return `${numFmt.format(value)} ms`;
  if (metric === "ram") return `${numFmt.format(value)} MiB`;
  return `${numFmt.format(value)} s`;
}

function formatTick(val: number, metric: BenchmarkMetric): string {
  if (val === 0) return "0";
  if (metric === "rps") {
    return val >= 1000 ? `${+(val / 1000).toFixed(val % 1000 === 0 ? 0 : 1)}k` : `${Math.round(val)}`;
  }
  if (metric === "p99") return `${+val.toFixed(1)}`;
  return `${Math.round(val)}`;
}

export function BenchmarkLab({ lang }: BenchmarkLabProps) {
  const [scenarioId, setScenarioId] =
    useState<BenchmarkScenarioId>("edge_gzip");
  const [metric, setMetric] = useState<BenchmarkMetric>("rps");
  const [hoveredAdapter, setHoveredAdapter] = useState<string | null>(null);
  const [showMethodology, setShowMethodology] = useState(false);

  const scenario = useMemo(
    () => BENCHMARKS.find((s) => s.id === scenarioId) ?? BENCHMARKS[0]!,
    [scenarioId],
  );

  const maxValue = useMemo(() => {
    const vals = scenario.rows.map((r) => r[metric]);
    return Math.max(...vals, 1);
  }, [scenario, metric]);

  const locale = lang === "pt" ? "pt-BR" : "en-US";
  const fmt = (n: number, digits = 2) =>
    new Intl.NumberFormat(locale, {
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(n);

  return (
    <section
      id="benchmarks"
      className="relative border-b border-white/[0.08] py-12 sm:py-14"
    >
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        {/* Editorial Header */}
        <motion.div
          initial={{ opacity: 0, y: 16 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.48, ease: EASE_OUT }}
          className="flex flex-col justify-between gap-6 lg:flex-row lg:items-end"
        >
          <div className="max-w-2xl">
            <div className="flex items-center gap-3 font-mono text-[11px] font-medium uppercase tracking-[0.14em]">
              <span className="text-[#66656E]">{UI_COPY.benchmarks.index}</span>
              <span className="text-[#F26522]">
                {UI_COPY.benchmarks.eyebrow[lang]}
              </span>
            </div>
            <h2 className="mt-3 text-[clamp(1.85rem,3.6vw,2.85rem)] font-medium leading-[1.08] tracking-[-0.035em] text-[#F4F3EF]">
              {UI_COPY.benchmarks.title[lang]}
            </h2>
            <p className="mt-3 max-w-[60ch] text-[14.5px] leading-[1.65] text-[#9B9AA2] sm:text-[15px]">
              {UI_COPY.benchmarks.subtitle[lang]}
            </p>
          </div>

          <a
            href={scenario.sourceUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="pressable inline-flex w-fit items-center gap-2 rounded-lg border border-white/[0.1] bg-[#121216] px-3 py-1.5 font-mono text-[11px] text-[#9B9AA2] hover:border-white/[0.24] hover:text-[#F4F3EF]"
          >
            <span className="text-[#2DD4BF]">commit {scenario.commit}</span>
            <span className="text-white/20">·</span>
            <span>{scenario.ladder}</span>
            <ExternalLink className="h-3 w-3 opacity-70" />
          </a>
        </motion.div>

        {/* Laboratory Surface */}
        <motion.div
          initial={{ opacity: 0, y: 18 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.52, delay: 0.06, ease: EASE_OUT }}
          className="monolith-surface mt-5 overflow-hidden rounded-2xl"
        >
          {/* Controls Rail */}
          <div className="flex flex-col justify-between gap-3 border-b border-white/[0.08] bg-white/[0.015] p-4 lg:flex-row lg:items-center lg:px-6">
            <div
              role="group"
              aria-label="Benchmark scenario"
              className="flex flex-wrap gap-1 rounded-xl bg-[#0B0B0D]/80 p-1"
            >
              {BENCHMARKS.map((item) => {
                const active = item.id === scenarioId;
                return (
                  <button
                    key={item.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setScenarioId(item.id)}
                    className={cn(
                      "pressable relative z-10 cursor-pointer rounded-lg px-3 py-1.5 text-[12px] font-medium transition-colors",
                      active
                        ? "text-[#F4F3EF]"
                        : "text-[#7E7D86] hover:text-[#D9D8D3]",
                    )}
                  >
                    {active && (
                      <motion.span
                        layoutId="bench-scenario-pill"
                        transition={SPRING_INDICATOR}
                        className="absolute inset-0 -z-10 rounded-lg border border-white/[0.1] bg-[#1C1C22]"
                      />
                    )}
                    {item.shortLabel[lang]}
                  </button>
                );
              })}
            </div>

            <div
              role="group"
              aria-label="Benchmark metric"
              className="flex flex-wrap gap-1 rounded-xl bg-[#0B0B0D]/80 p-1"
            >
              {METRICS.map((m) => {
                const active = m === metric;
                return (
                  <button
                    key={m}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setMetric(m)}
                    className={cn(
                      "pressable relative z-10 cursor-pointer rounded-lg px-2.5 py-1.5 font-mono text-[11px] font-medium transition-colors",
                      active
                        ? "text-[#0B0B0D]"
                        : "text-[#7E7D86] hover:text-[#D9D8D3]",
                    )}
                  >
                    {active && (
                      <motion.span
                        layoutId="bench-metric-pill"
                        transition={SPRING_INDICATOR}
                        className="absolute inset-0 -z-10 rounded-lg bg-[#F4F3EF]"
                      />
                    )}
                    {UI_COPY.benchmarks.metrics[m][lang]}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Active Callout + Direction Label */}
          <div className="flex flex-col justify-between gap-2 border-b border-white/[0.06] px-5 py-4 sm:flex-row sm:items-center sm:px-6">
            <AnimatePresence mode="wait" initial={false}>
              <motion.p
                key={`${scenarioId}-${lang}`}
                initial={{ opacity: 0, y: 4 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -3 }}
                transition={{ duration: 0.18, ease: EASE_OUT }}
                className="text-[13px] font-medium text-[#2DD4BF] sm:text-[13.5px]"
              >
                {scenario.callout[lang]}
              </motion.p>
            </AnimatePresence>
            <span className="shrink-0 font-mono text-[11px] text-[#9B9AA2]">
              {UI_COPY.benchmarks.metricNotes[metric][lang]}
            </span>
          </div>

          {/* Bespoke GPU-Accelerated Precision Bar Visualizer */}
          <div className="relative px-5 pb-4 pt-4 sm:px-6 sm:pb-4 sm:pt-5">
            {/* Calibrated vertical datum lines aligned with the bar track */}
            <div className="hidden grid-cols-[158px_1fr_92px] gap-4 pb-2 sm:grid">
              <div />
              <div className="flex justify-between font-mono text-[10px] text-[#66656E] tabular-nums">
                {[0, 0.25, 0.5, 0.75, 1].map((frac) => (
                  <span key={frac}>{formatTick(maxValue * frac, metric)}</span>
                ))}
              </div>
              <div />
            </div>

            <div className="relative">
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-y-0 left-[174px] right-[108px] hidden justify-between sm:flex"
              >
                {[0, 0.25, 0.5, 0.75, 1].map((tick) => (
                  <span key={tick} className="h-full w-px bg-white/[0.065]" />
                ))}
              </div>

              <div className="relative flex flex-col gap-3">
              {scenario.rows.map((row) => {
                const value = row[metric];
                const ratio = Math.max(0.025, Math.min(1, value / maxValue));
                const isDimmed =
                  hoveredAdapter !== null && hoveredAdapter !== row.adapter;
                const isHighlighted = hoveredAdapter === row.adapter;
                const isCap = metric === "rps" && Boolean(row.cap);

                return (
                  <div
                    key={row.adapter}
                    onMouseEnter={() => setHoveredAdapter(row.adapter)}
                    onMouseLeave={() => setHoveredAdapter(null)}
                    className={cn(
                      "group grid cursor-default grid-cols-1 items-center gap-2 rounded-lg py-1.5 transition-opacity duration-150 sm:grid-cols-[158px_1fr_92px] sm:gap-4",
                      isDimmed ? "opacity-40" : "opacity-100",
                    )}
                  >
                    <div className="flex items-center justify-between gap-2 sm:block">
                      <span
                        className={cn(
                          "font-mono text-[12px] font-medium sm:text-[12.5px]",
                          LABEL_COLORS[row.adapter],
                        )}
                      >
                        {row.label}
                      </span>
                      <span className="font-mono text-[12px] font-medium text-[#F4F3EF] tabular-nums sm:hidden">
                        {formatMetricValue(
                          metric,
                          value,
                          row.rpsLabel,
                          row.cap,
                          lang,
                        )}
                      </span>
                    </div>

                    {/* Track + GPU scaleX bar */}
                    <div className="relative h-7 w-full overflow-hidden rounded-md bg-white/[0.035]">
                      <motion.div
                        initial={false}
                        animate={{ scaleX: ratio }}
                        transition={T_BAR}
                        style={{ transformOrigin: "left center" }}
                        className={cn(
                          "relative h-full w-full rounded-md",
                          BAR_COLORS[row.adapter],
                          isCap && "cap-hatch",
                          isHighlighted && "brightness-115",
                        )}
                      />
                      {isCap && (
                        <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 rounded bg-[#0B0B0D]/80 px-1.5 py-0.5 font-mono text-[9.5px] uppercase tracking-wider text-[#F4F3EF]">
                          {UI_COPY.benchmarks.capHint[lang]}
                        </span>
                      )}
                    </div>

                    {/* Exact Metric Readout */}
                    <div className="hidden text-right font-mono text-[13px] font-medium text-[#F4F3EF] tabular-nums sm:block">
                      {formatMetricValue(
                        metric,
                        value,
                        row.rpsLabel,
                        row.cap,
                        lang,
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
            </div>

            {/* Subtle hover detail strip (fixed height — zero CLS!) */}
            <div className="mt-4 flex min-h-[22px] flex-wrap items-center justify-between gap-2 border-t border-white/[0.06] pt-3 font-mono text-[11px] text-[#8D8C95]">
              <span className="text-pretty">
                {hoveredAdapter
                  ? (() => {
                      const active = scenario.rows.find(
                        (r) => r.adapter === hoveredAdapter,
                      );
                      return active
                        ? `${active.label} → ${active.nextStepNote[lang]}`
                        : scenario.footnote[lang];
                    })()
                  : scenario.footnote[lang]}
              </span>
            </div>
          </div>

          {/* Precision Data Table */}
          <div className="overflow-x-auto border-t border-white/[0.08] bg-[#0B0B0D]/75">
            <table className="w-full min-w-[640px] border-collapse text-left">
              <thead>
                <tr className="border-b border-white/[0.07] font-mono text-[10.5px] uppercase tracking-[0.08em] text-[#66656E]">
                  <th className="px-5 py-3 font-medium sm:px-6">
                    {UI_COPY.benchmarks.colAdapter[lang]}
                  </th>
                  <th className="px-4 py-3 text-right font-medium">
                    {UI_COPY.benchmarks.colRps[lang]}
                  </th>
                  <th className="px-4 py-3 text-right font-medium">
                    {UI_COPY.benchmarks.colLat[lang]}
                  </th>
                  <th className="px-4 py-3 text-right font-medium">
                    {UI_COPY.benchmarks.colRam[lang]}
                  </th>
                  <th className="px-5 py-3 text-right font-medium sm:px-6">
                    {UI_COPY.benchmarks.colCpu[lang]}
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.05] font-mono text-[12.5px] tabular-nums">
                {scenario.rows.map((row) => {
                  const isNative = row.adapter === "nestjx-native";
                  const isOffload = row.adapter === "nestjx";
                  const isHovered = hoveredAdapter === row.adapter;
                  return (
                    <tr
                      key={row.adapter}
                      onMouseEnter={() => setHoveredAdapter(row.adapter)}
                      onMouseLeave={() => setHoveredAdapter(null)}
                      className={cn(
                        "transition-colors duration-150",
                        isNative && "bg-[#F26522]/[0.07]",
                        isOffload && "bg-[#B86A35]/[0.035]",
                        isHovered && "bg-white/[0.05]",
                      )}
                    >
                      <td className="px-5 py-2.5 sm:px-6">
                        <span
                          className={cn(
                            "font-medium",
                            isNative
                              ? "text-[#F26522]"
                              : isOffload
                                ? "text-[#F0B27A]"
                                : LABEL_COLORS[row.adapter],
                          )}
                        >
                          {row.label}
                        </span>
                      </td>
                      <td className="px-4 py-2.5 text-right text-[#F4F3EF]">
                        {row.rpsLabel}
                        {row.cap && (
                          <span className="ml-1.5 rounded border border-[#F26522]/30 bg-[#F26522]/10 px-1 py-0.5 text-[9.5px] text-[#F26522]">
                            cap
                          </span>
                        )}
                      </td>
                      <td className="px-4 py-2.5 text-right text-[#D9D8D3]">
                        {fmt(row.p95)} / {fmt(row.p99)}
                      </td>
                      <td className="px-4 py-2.5 text-right text-[#D9D8D3]">
                        {fmt(row.ram, 1)}
                      </td>
                      <td className="px-5 py-2.5 text-right text-[#D9D8D3] sm:px-6">
                        {fmt(row.cpu, 1)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>

          {/* Scenario-specific honesty note */}
          {scenario.caveat && (
            <div className="flex items-start gap-2.5 border-t border-white/[0.07] bg-[#F26522]/[0.04] px-5 py-3 text-[12px] leading-relaxed text-[#D9D8D3] sm:px-6">
              <Info className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#F26522]" />
              <span>{scenario.caveat[lang]}</span>
            </div>
          )}

          {/* Collapsible Methodology Disclosure */}
          <div className="border-t border-white/[0.07] bg-[#0B0B0D]/90">
            <button
              type="button"
              aria-expanded={showMethodology}
              onClick={() => setShowMethodology((prev) => !prev)}
              className="flex w-full cursor-pointer items-center justify-between px-5 py-3 text-left text-[12px] font-medium text-[#9B9AA2] transition-colors hover:text-[#F4F3EF] sm:px-6"
            >
              <span className="inline-flex items-center gap-2">
                <span>{UI_COPY.benchmarks.honestyToggle[lang]}</span>
                <span className="hidden font-mono text-[10.5px] text-[#66656E] sm:inline">
                  {scenario.sourceFile}
                </span>
              </span>
              <ChevronDown
                className={cn(
                  "h-3.5 w-3.5 transition-transform duration-200",
                  showMethodology && "rotate-180",
                )}
              />
            </button>

            <AnimatePresence initial={false}>
              {showMethodology && (
                <motion.div
                  initial={{ opacity: 0, clipPath: "inset(0 0 100% 0)" }}
                  animate={{ opacity: 1, clipPath: "inset(0 0 0% 0)" }}
                  exit={{ opacity: 0, clipPath: "inset(0 0 100% 0)" }}
                  transition={{ duration: 0.24, ease: EASE_OUT }}
                  className="border-t border-white/[0.06] px-5 pb-4 pt-3 text-[12.5px] leading-[1.65] text-[#9B9AA2] sm:px-6"
                >
                  <p>{UI_COPY.benchmarks.honestyBody[lang]}</p>
                  <a
                    href={scenario.sourceUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="mt-2.5 inline-flex items-center gap-1.5 font-mono text-[11px] text-[#F26522] hover:text-[#FF7E42]"
                  >
                    <span>{UI_COPY.benchmarks.rawLink[lang]}</span>
                    <ExternalLink className="h-3 w-3" />
                  </a>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </motion.div>
      </div>
    </section>
  );
}
