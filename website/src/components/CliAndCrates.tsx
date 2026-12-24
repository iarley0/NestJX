import { Check, Copy } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import {
  BINARY_SIZE,
  CLI_COMMANDS,
  type CliCommandId,
  CRATES,
  type Lang,
  UI_COPY,
} from "@/data/content";
import {
  EASE_OUT,
  SPRING_INDICATOR,
  SPRING_POP,
  VIEWPORT_ONCE,
} from "@/lib/motion";
import { cn } from "@/lib/utils";

interface CliAndCratesProps {
  lang: Lang;
  onCopy: (value: string) => void;
}

const CLI_IDS: CliCommandId[] = ["new", "dev", "build"];

const PLANE_LABEL: Record<
  (typeof CRATES)[number]["plane"],
  { en: string; pt: string; tone: string }
> = {
  foundation: { en: "Foundation", pt: "Base", tone: "text-[#C5C4CC]" },
  edge: { en: "Edge & Transport", pt: "Edge & Transporte", tone: "text-[#F26522]" },
  native: { en: "Native Runtime", pt: "Runtime Nativo", tone: "text-[#2DD4BF]" },
  bridge: { en: "Isolated Bridge", pt: "Ponte Isolada", tone: "text-[#EAB308]" },
};

export function CliAndCrates({ lang, onCopy }: CliAndCratesProps) {
  const [cliId, setCliId] = useState<CliCommandId>("new");
  const [copied, setCopied] = useState(false);
  const [selectedCrateId, setSelectedCrateId] = useState("nestjx-native");

  const cliEntry = CLI_COMMANDS[cliId];
  const selectedCrate = useMemo(
    () => CRATES.find((c) => c.id === selectedCrateId) ?? CRATES[0]!,
    [selectedCrateId],
  );

  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(t);
  }, [copied]);

  const handleCopy = () => {
    onCopy(cliEntry.cmd);
    setCopied(true);
  };

  const planes: (typeof CRATES)[number]["plane"][] = [
    "foundation",
    "edge",
    "native",
    "bridge",
  ];

  return (
    <section
      id="cli"
      className="border-b border-white/[0.08] py-20 sm:py-28"
    >
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <div className="grid grid-cols-1 gap-12 lg:grid-cols-12 lg:gap-10">
          {/* Left: nestjx-cli Terminal */}
          <motion.div
            initial={{ opacity: 0, y: 16 }}
            whileInView={{ opacity: 1, y: 0 }}
            viewport={VIEWPORT_ONCE}
            transition={{ duration: 0.48, ease: EASE_OUT }}
            className="flex flex-col lg:col-span-5"
          >
            <div className="flex items-center gap-3 font-mono text-[11px] font-medium uppercase tracking-[0.14em]">
              <span className="text-[#66656E]">{UI_COPY.cli.index}</span>
              <span className="text-[#F26522]">{UI_COPY.cli.eyebrow}</span>
            </div>
            <h2 className="mt-3 text-[clamp(1.65rem,3vw,2.25rem)] font-medium leading-[1.1] tracking-[-0.035em] text-[#F4F3EF]">
              {UI_COPY.cli.title[lang]}
            </h2>
            <p className="mt-3 text-[14.5px] leading-[1.65] text-[#9B9AA2]">
              {UI_COPY.cli.subtitle[lang]}
            </p>

            {/* Command tabs + copy */}
            <div className="mt-7 flex flex-wrap items-center justify-between gap-2">
              <div
                role="tablist"
                aria-label="CLI command"
                className="flex gap-1 rounded-xl border border-white/[0.08] bg-[#111115] p-1"
              >
                {CLI_IDS.map((id) => {
                  const active = id === cliId;
                  return (
                    <button
                      key={id}
                      role="tab"
                      type="button"
                      aria-selected={active}
                      onClick={() => {
                        setCliId(id);
                        setCopied(false);
                      }}
                      className={cn(
                        "pressable relative z-10 cursor-pointer rounded-lg px-2.5 py-1.5 font-mono text-[11.5px] font-medium transition-colors",
                        active
                          ? "text-[#F4F3EF]"
                          : "text-[#7E7D86] hover:text-[#D9D8D3]",
                      )}
                    >
                      {active && (
                        <motion.span
                          layoutId="cli-tab-pill"
                          transition={SPRING_INDICATOR}
                          className="absolute inset-0 -z-10 rounded-lg border border-white/[0.1] bg-[#1D1D24]"
                        />
                      )}
                      nestjx {id}
                    </button>
                  );
                })}
              </div>

              <button
                type="button"
                onClick={handleCopy}
                className="pressable inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#131317] px-2.5 py-1.5 text-[11.5px] font-medium text-[#9B9AA2] hover:border-[#F26522]/50 hover:text-[#F4F3EF]"
              >
                <AnimatePresence mode="wait" initial={false}>
                  {copied ? (
                    <motion.span
                      key="copied"
                      initial={{ opacity: 0, scale: 0.72 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.72 }}
                      transition={SPRING_POP}
                      className="inline-flex items-center gap-1 text-[#2DD4BF]"
                    >
                      <Check className="h-3 w-3" />
                      <span>{UI_COPY.common.copied[lang]}</span>
                    </motion.span>
                  ) : (
                    <motion.span
                      key="copy"
                      initial={{ opacity: 0, scale: 0.72 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.72 }}
                      transition={SPRING_POP}
                      className="inline-flex items-center gap-1"
                    >
                      <Copy className="h-3 w-3" />
                      <span>{UI_COPY.common.copy[lang]}</span>
                    </motion.span>
                  )}
                </AnimatePresence>
              </button>
            </div>

            {/* Terminal window — fixed min-height to eliminate shift */}
            <div className="monolith-surface mt-3 flex flex-1 flex-col overflow-hidden rounded-2xl">
              <div className="flex items-center justify-between border-b border-white/[0.07] bg-white/[0.015] px-4 py-2 font-mono text-[10.5px] text-[#66656E]">
                <span>linux x86_64 · real stdout</span>
                <span className="text-[#2DD4BF]">exit 0</span>
              </div>
              <div className="code-scroll min-h-[168px] flex-1 overflow-x-auto bg-[#08080A]/90 p-4 font-mono text-[12px] leading-[1.72]">
                <AnimatePresence mode="wait" initial={false}>
                  <motion.div
                    key={cliId}
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    exit={{ opacity: 0 }}
                    transition={{ duration: 0.14, ease: EASE_OUT }}
                  >
                    {cliEntry.lines.map((line, i) => (
                      <motion.div
                        key={line.text}
                        initial={{ opacity: 0, y: 4 }}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{
                          duration: 0.2,
                          delay: i * 0.032,
                          ease: EASE_OUT,
                        }}
                        className={cn(
                          "whitespace-pre",
                          line.tone === "prompt" && "font-medium text-[#F4F3EF]",
                          line.tone === "ok" && "text-[#2DD4BF]",
                          line.tone === "accent" && "text-[#F26522]",
                          line.tone === "muted" && "text-[#8D8C95]",
                        )}
                      >
                        {line.text}
                      </motion.div>
                    ))}
                  </motion.div>
                </AnimatePresence>
              </div>
              {/* Bottom artifact metadata bar matching right card's grounded finish */}
              <div className="grid grid-cols-3 divide-x divide-white/[0.07] border-t border-white/[0.07] bg-white/[0.015] px-4 py-3 font-mono text-[11px]">
                <div>
                  <div className="text-[9.5px] uppercase tracking-[0.08em] text-[#66656E]">
                    {lang === "pt" ? "Artefato" : "Artifact"}
                  </div>
                  <div className="mt-0.5 text-[#F4F3EF] tabular-nums">
                    {lang === "pt"
                      ? `${BINARY_SIZE.mibPt}\u00A0MiB`
                      : `${BINARY_SIZE.mibEn}\u00A0MiB`}
                  </div>
                </div>
                <div className="pl-3">
                  <div className="text-[9.5px] uppercase tracking-[0.08em] text-[#66656E]">
                    {lang === "pt" ? "Alvo" : "Target"}
                  </div>
                  <div className="mt-0.5 text-[#D9D8D3]">x86_64 ELF</div>
                </div>
                <div className="pl-3">
                  <div className="text-[9.5px] uppercase tracking-[0.08em] text-[#66656E]">
                    OpenAPI
                  </div>
                  <div className="mt-0.5 text-[#2DD4BF]">/docs 3.1</div>
                </div>
              </div>
            </div>
          </motion.div>

          {/* Right: Interactive 9-Crate Architecture Topology */}
          <motion.div
            initial={{ opacity: 0, y: 16 }}
            whileInView={{ opacity: 1, y: 0 }}
            viewport={VIEWPORT_ONCE}
            transition={{ duration: 0.48, delay: 0.08, ease: EASE_OUT }}
            className="flex flex-col lg:col-span-7"
          >
            <div className="flex items-center gap-3 font-mono text-[11px] font-medium uppercase tracking-[0.14em]">
              <span className="text-[#66656E]">05</span>
              <span className="text-[#F26522]">
                {UI_COPY.cli.cratesEyebrow[lang]}
              </span>
            </div>
            <h2 className="mt-3 text-[clamp(1.65rem,3vw,2.25rem)] font-medium leading-[1.1] tracking-[-0.035em] text-[#F4F3EF]">
              {UI_COPY.cli.cratesTitle[lang]}
            </h2>
            <p className="mt-3 text-[14.5px] leading-[1.65] text-[#9B9AA2]">
              {UI_COPY.cli.cratesSubtitle[lang]}
            </p>

            <div className="monolith-surface mt-7 rounded-2xl p-4 sm:p-5">
              <div className="space-y-3.5">
                {planes.map((plane) => {
                  const planeCrates = CRATES.filter((c) => c.plane === plane);
                  const meta = PLANE_LABEL[plane];
                  const isBridge = plane === "bridge";

                  return (
                    <div
                      key={plane}
                      className={cn(
                        isBridge &&
                          "border-t border-dashed border-[#EAB308]/35 pt-3.5",
                      )}
                    >
                      <div
                        className={cn(
                          "mb-2 font-mono text-[10px] uppercase tracking-[0.12em]",
                          meta.tone,
                        )}
                      >
                        {meta[lang]}
                      </div>
                      <div
                        className={cn(
                          "grid gap-2",
                          planeCrates.length === 4
                            ? "grid-cols-2 sm:grid-cols-4"
                            : planeCrates.length === 2
                              ? "grid-cols-2"
                              : "grid-cols-1 sm:grid-cols-[1fr_1fr]",
                        )}
                      >
                        {planeCrates.map((crate) => {
                          const isSelected = crate.id === selectedCrateId;
                          const isDep = selectedCrate.deps.includes(crate.id);

                          return (
                            <button
                              key={crate.id}
                              type="button"
                              onClick={() => setSelectedCrateId(crate.id)}
                              onMouseEnter={() => setSelectedCrateId(crate.id)}
                              className={cn(
                                "pressable flex cursor-pointer items-center justify-between rounded-lg border px-3 py-2.5 text-left font-mono text-[12px] transition-colors",
                                isSelected
                                  ? isBridge
                                    ? "border-[#EAB308]/70 bg-[#EAB308]/[0.1] text-[#F4F3EF]"
                                    : "border-[#F26522]/70 bg-[#F26522]/[0.1] text-[#F4F3EF]"
                                  : isDep
                                    ? "border-[#2DD4BF]/50 bg-[#2DD4BF]/[0.07] text-[#E4E3DF]"
                                    : "border-white/[0.07] bg-[#0E0E12] text-[#9B9AA2] hover:border-white/[0.2] hover:text-[#F4F3EF]",
                              )}
                            >
                              <span className="whitespace-nowrap">{crate.id}</span>
                              {isDep && !isSelected && (
                                <span
                                  aria-hidden="true"
                                  className="ml-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-[#2DD4BF]"
                                />
                              )}
                            </button>
                          );
                        })}
                        {isBridge && (
                          <div className="flex items-center rounded-lg border border-dashed border-[#EAB308]/25 bg-[#EAB308]/[0.02] px-3 py-2 font-mono text-[10.5px] text-[#B8A96B]">
                            {lang === "pt"
                              ? "Único crate ligado ao napi-rs / V8"
                              : "Only crate linking napi-rs / V8"}
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>

              {/* Fixed-height inspector bar (zero CLS) */}
              <div className="mt-4 min-h-[104px] rounded-xl border border-white/[0.07] bg-[#0B0B0D]/90 p-4">
                <AnimatePresence mode="wait" initial={false}>
                  <motion.div
                    key={`${selectedCrate.id}-${lang}`}
                    initial={{ opacity: 0, y: 3 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0, y: -3 }}
                    transition={{ duration: 0.15, ease: EASE_OUT }}
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-mono text-[13px] font-medium text-[#F4F3EF]">
                        {selectedCrate.id}
                      </span>
                      <span className="font-mono text-[10.5px] text-[#7E7D86]">
                        {selectedCrate.keyTypes}
                      </span>
                    </div>
                    <p className="mt-1.5 text-[13px] leading-[1.55] text-[#9B9AA2]">
                      {selectedCrate.summary[lang]}
                    </p>
                    <div className="mt-2.5 flex flex-wrap items-center gap-1.5 font-mono text-[10.5px]">
                      {selectedCrate.deps.length > 0 ? (
                        <>
                          <span className="text-[#66656E]">
                            {UI_COPY.cli.depsLabel[lang]}:
                          </span>
                          {selectedCrate.deps.map((dep) => (
                            <span
                              key={dep}
                              className="whitespace-nowrap rounded border border-[#2DD4BF]/30 bg-[#2DD4BF]/[0.08] px-1.5 py-0.5 text-[#2DD4BF]"
                            >
                              {dep}
                            </span>
                          ))}
                        </>
                      ) : (
                        <span className="text-[#2DD4BF]">
                          {UI_COPY.cli.noDeps[lang]}
                        </span>
                      )}
                    </div>
                  </motion.div>
                </AnimatePresence>
              </div>
            </div>
          </motion.div>
        </div>
      </div>
    </section>
  );
}
