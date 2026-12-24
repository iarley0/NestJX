import { RotateCcw, ShieldCheck } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import {
  type Lang,
  PIPELINE_NODES,
  PIPELINE_SCENARIOS,
  type PipelineScenarioId,
  UI_COPY,
} from "@/data/content";
import { EASE_OUT, SPRING_INDICATOR, VIEWPORT_ONCE } from "@/lib/motion";
import { cn } from "@/lib/utils";

interface EdgePipelineProps {
  lang: Lang;
}

export function EdgePipeline({ lang }: EdgePipelineProps) {
  const [scenarioId, setScenarioId] =
    useState<PipelineScenarioId>("rate_limit");
  const [pulseKey, setPulseKey] = useState(0);
  const [activeStep, setActiveStep] = useState<number>(0);
  const [settled, setSettled] = useState(false);

  const scenario = useMemo(
    () =>
      PIPELINE_SCENARIOS.find((s) => s.id === scenarioId) ??
      PIPELINE_SCENARIOS[0]!,
    [scenarioId],
  );

  // Step the request pulse crisply along the real layer sequence (interruptible on click)
  useEffect(() => {
    setSettled(false);
    setActiveStep(0);
    const timers: number[] = [];
    const stepMs = 155;

    for (let i = 1; i <= scenario.travelStopIndex; i += 1) {
      timers.push(
        window.setTimeout(() => {
          setActiveStep(i);
        }, i * stepMs),
      );
    }

    timers.push(
      window.setTimeout(() => {
        setSettled(true);
      }, (scenario.travelStopIndex + 1) * stepMs),
    );

    return () => {
      for (const id of timers) window.clearTimeout(id);
    };
  }, [scenarioId, pulseKey, scenario.travelStopIndex]);

  const handleSelect = (id: PipelineScenarioId) => {
    if (id === scenarioId) {
      setPulseKey((k) => k + 1);
    } else {
      setScenarioId(id);
    }
  };

  const rustNodes = PIPELINE_NODES.filter((n) => n.side === "rust");
  const dispatchNodes = PIPELINE_NODES.filter((n) => n.side === "dispatch");

  const renderNode = (
    node: (typeof PIPELINE_NODES)[number],
    globalIndex: number,
  ) => {
    const reached = globalIndex <= activeStep;
    const isShortCircuit =
      settled && scenario.shortCircuitNode === node.id;
    const isSkipped =
      settled && scenario.skippedNodes.includes(node.id);
    const isPulseHere = !settled && activeStep === globalIndex;

    return (
      <div
        key={node.id}
        className={cn(
          "relative flex min-h-[118px] flex-col rounded-xl border p-3.5 transition-[border-color,background-color,opacity] duration-200",
          isShortCircuit
            ? "border-[#2DD4BF]/70 bg-[#2DD4BF]/[0.09]"
            : isPulseHere
              ? "border-[#F26522]/80 bg-[#F26522]/[0.09]"
              : isSkipped
                ? "border-dashed border-white/[0.11] bg-[#0B0B0D]/50 opacity-50"
                : reached
                  ? "border-[#F26522]/40 bg-[#15151A]"
                  : "border-white/[0.08] bg-[#111115]",
        )}
      >
        {/* Subtle short-circuit ripple (compositor transform + opacity only) */}
        <AnimatePresence>
          {isShortCircuit && (
            <motion.span
              key={`ripple-${pulseKey}`}
              initial={{ opacity: 0.65, scale: 0.92 }}
              animate={{ opacity: 0, scale: 1.07 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.55, ease: EASE_OUT }}
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 rounded-xl border border-[#2DD4BF]"
            />
          )}
        </AnimatePresence>

        {/* Active request dot */}
        <div className="flex items-center justify-between gap-2">
          <span className="font-mono text-[10px] tracking-[0.04em] text-[#7E7D86]">
            {node.index} · {node.crate}
          </span>
          <span
            aria-hidden="true"
            className={cn(
              "h-2 w-2 shrink-0 rounded-full transition-colors duration-150",
              isShortCircuit
                ? "bg-[#2DD4BF]"
                : isPulseHere
                  ? "bg-[#F26522]"
                  : reached && !isSkipped
                    ? "bg-[#F26522]"
                    : "bg-white/[0.14]",
            )}
          />
        </div>

        <div className="mt-4">
          <div className="flex items-center gap-1.5 text-[14px] font-medium text-[#F4F3EF]">
            <span>{node.title}</span>
            {isShortCircuit && (
              <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-[#2DD4BF]" />
            )}
          </div>
          <div className="mt-1 text-[11.5px] leading-[1.45] text-[#8D8C95]">
            {node.detail[lang]}
          </div>
        </div>
      </div>
    );
  };

  return (
    <section
      id="pipeline"
      className="relative border-b border-white/[0.08] py-20 sm:py-28"
    >
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <motion.div
          initial={{ opacity: 0, y: 16 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.48, ease: EASE_OUT }}
          className="flex flex-col justify-between gap-6 lg:flex-row lg:items-end"
        >
          <div className="max-w-2xl">
            <div className="flex items-center gap-3 font-mono text-[11px] font-medium uppercase tracking-[0.14em]">
              <span className="text-[#66656E]">{UI_COPY.pipeline.index}</span>
              <span className="text-[#F26522]">
                {UI_COPY.pipeline.eyebrow[lang]}
              </span>
            </div>
            <h2 className="mt-3 text-balance text-[clamp(1.85rem,3.6vw,2.85rem)] font-medium leading-[1.08] tracking-[-0.035em] text-[#F4F3EF]">
              {UI_COPY.pipeline.title[lang]}
            </h2>
            <p className="mt-3 max-w-[60ch] text-[14.5px] leading-[1.65] text-[#9B9AA2] sm:text-[15px]">
              {UI_COPY.pipeline.subtitle[lang]}
            </p>
          </div>

          <button
            type="button"
            onClick={() => setPulseKey((k) => k + 1)}
            className="pressable inline-flex w-fit cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.12] bg-[#131317] px-3 py-1.5 text-[12px] font-medium text-[#E4E3DF] hover:border-white/[0.26] hover:text-white"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>{UI_COPY.pipeline.replay[lang]}</span>
          </button>
        </motion.div>

        {/* Scenario Selector */}
        <div
          role="group"
          aria-label="Pipeline simulation scenario"
          className="mt-8 flex flex-wrap gap-1.5 rounded-xl border border-white/[0.08] bg-[#111115] p-1.5 w-fit"
        >
          {PIPELINE_SCENARIOS.map((sc) => {
            const active = sc.id === scenarioId;
            return (
              <button
                key={sc.id}
                type="button"
                aria-pressed={active}
                onClick={() => handleSelect(sc.id)}
                className={cn(
                  "pressable relative z-10 cursor-pointer rounded-lg px-3 py-1.5 text-[12.5px] font-medium transition-colors",
                  active
                    ? "text-[#F4F3EF]"
                    : "text-[#84838C] hover:text-[#D9D8D3]",
                )}
              >
                {active && (
                  <motion.span
                    layoutId="pipeline-pill"
                    transition={SPRING_INDICATOR}
                    className="absolute inset-0 -z-10 rounded-lg border border-white/[0.1] bg-[#1D1D24]"
                  />
                )}
                {sc.pill[lang]}
              </button>
            );
          })}
        </div>

        {/* Architectural Track with explicit V8 Boundary */}
        <motion.div
          initial={{ opacity: 0, y: 18 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.52, delay: 0.05, ease: EASE_OUT }}
          className="monolith-surface mt-6 rounded-2xl p-5 sm:p-6"
        >
          <div className="mb-4 flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[#7E7D86]">
            <span>{scenario.requestSample}</span>
            <span className="text-[#9B9AA2]">
              {scenario.shortCircuitNode
                ? `← ${UI_COPY.pipeline.rustZone[lang]}`
                : `${UI_COPY.pipeline.rustZone[lang]} → ${UI_COPY.pipeline.dispatchZone[lang]}`}
            </span>
          </div>

          <div className="grid grid-cols-1 gap-4 lg:grid-cols-[4fr_auto_2fr] lg:items-stretch">
            {/* Rust Process Plane */}
            <div className="rounded-xl border border-white/[0.06] bg-[#0B0B0D]/60 p-3">
              <div className="mb-2.5 flex items-center justify-between px-1 font-mono text-[10px] uppercase tracking-[0.12em] text-[#2DD4BF]">
                <span>{UI_COPY.pipeline.rustZone[lang]}</span>
                <span>layers 01–04</span>
              </div>
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 xl:grid-cols-4">
                {rustNodes.map((node, i) => renderNode(node, i))}
              </div>
            </div>

            {/* Dashed NAPI / V8 Boundary Fence */}
            <div className="flex items-center justify-center gap-2 lg:flex-col lg:px-1">
              <div className="h-px flex-1 border-t border-dashed border-[#F26522]/45 lg:h-auto lg:w-px lg:border-l lg:border-t-0" />
              <span className="whitespace-nowrap rounded border border-[#F26522]/30 bg-[#F26522]/[0.08] px-2 py-1 font-mono text-[9.5px] font-medium uppercase tracking-[0.1em] text-[#F26522] lg:[writing-mode:vertical-rl] lg:rotate-180 lg:px-1 lg:py-2">
                {UI_COPY.pipeline.boundaryLabel[lang]}
              </span>
              <div className="h-px flex-1 border-t border-dashed border-[#F26522]/45 lg:h-auto lg:w-px lg:border-l lg:border-t-0" />
            </div>

            {/* Dispatch & Post-Edge Plane */}
            <div className="rounded-xl border border-white/[0.06] bg-[#0B0B0D]/60 p-3">
              <div className="mb-2.5 flex items-center justify-between px-1 font-mono text-[10px] uppercase tracking-[0.12em] text-[#7E7D86]">
                <span>{UI_COPY.pipeline.dispatchZone[lang]}</span>
                <span>05–06</span>
              </div>
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                {dispatchNodes.map((node, i) => renderNode(node, i + 4))}
              </div>
            </div>
          </div>

          {/* Telemetry Inspector — top-aligned columns, wider Prometheus readout */}
          <div className="mt-5 grid grid-cols-1 items-start gap-4 rounded-xl border border-white/[0.07] bg-[#0B0B0D]/90 p-5 md:grid-cols-12">
            {/* Big V8 Crossing Counter */}
            <div className="flex items-center gap-4 border-b border-white/[0.07] pb-4 md:col-span-2 md:flex-col md:items-start md:justify-start md:gap-2 md:border-b-0 md:border-r md:pb-0 md:pr-4">
              <span className="font-mono text-[10.5px] uppercase tracking-[0.12em] text-[#66656E]">
                {UI_COPY.pipeline.v8CounterLabel[lang]}
              </span>
              <AnimatePresence mode="wait" initial={false}>
                <motion.span
                  key={scenario.v8Crossings}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -6 }}
                  transition={{ duration: 0.18, ease: EASE_OUT }}
                  className={cn(
                    "font-mono text-[38px] font-medium leading-none tracking-[-0.04em] tabular-nums",
                    scenario.v8Crossings === 0
                      ? "text-[#2DD4BF]"
                      : "text-[#F26522]",
                  )}
                >
                  {scenario.v8Crossings}
                </motion.span>
              </AnimatePresence>
            </div>

            {/* Explanation */}
            <div className="md:col-span-5 md:px-1">
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={`${scenario.id}-${lang}`}
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -3 }}
                  transition={{ duration: 0.18, ease: EASE_OUT }}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <span
                      className={cn(
                        "rounded px-2 py-0.5 font-mono text-[11px] font-semibold",
                        scenario.tone === "verdigris"
                          ? "bg-[#2DD4BF]/15 text-[#2DD4BF]"
                          : "bg-[#F26522]/15 text-[#F26522]",
                      )}
                    >
                      HTTP {scenario.statusCode} · {scenario.statusLabel}
                    </span>
                    <span className="font-mono text-[11px] text-[#7E7D86]">
                      {scenario.v8Badge[lang]}
                    </span>
                  </div>
                  <p className="mt-2.5 text-[13.5px] leading-[1.6] text-[#B8B7BF]">
                    {scenario.explanation[lang]}
                  </p>
                </motion.div>
              </AnimatePresence>
            </div>

            {/* Exact Headers & Prometheus Counter */}
            <div className="rounded-lg border border-white/[0.06] bg-[#111115] p-3.5 font-mono text-[11px] md:col-span-5">
              <div className="mb-2 text-[10px] uppercase tracking-[0.1em] text-[#66656E]">
                {UI_COPY.pipeline.headersLabel[lang]}
              </div>
              <div className="code-scroll space-y-1 overflow-x-auto text-[#D9D8D3]">
                {scenario.headers.map((h) => (
                  <div key={h} className="whitespace-nowrap">
                    {h}
                  </div>
                ))}
                <div className="mt-2 whitespace-nowrap border-t border-white/[0.06] pt-2 text-[#F26522]">
                  {scenario.metricLine}
                </div>
              </div>
            </div>
          </div>
        </motion.div>
      </div>
    </section>
  );
}
