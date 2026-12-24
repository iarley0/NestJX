import { ArrowRight, Check, Copy } from "lucide-react";
import {
  AnimatePresence,
  motion,
  useMotionTemplate,
  useMotionValue,
} from "motion/react";
import { type PointerEvent, useEffect, useState } from "react";
import { CODE_TABS, type CodeMode, type Lang, UI_COPY } from "@/data/content";
import {
  EASE_OUT,
  heroLineVariants,
  SPRING_INDICATOR,
  SPRING_POP,
} from "@/lib/motion";
import { cn } from "@/lib/utils";

interface HeroProps {
  lang: Lang;
  onCopy: (value: string) => void;
}

export function Hero({ lang, onCopy }: HeroProps) {
  const [mode, setMode] = useState<CodeMode>("offload");
  const [copied, setCopied] = useState(false);
  const tab = CODE_TABS[mode];

  // Subtle pointer specular rim light on the code monolith (fine pointers only)
  const pointerX = useMotionValue(50);
  const pointerY = useMotionValue(0);
  const sheen = useMotionTemplate`radial-gradient(520px circle at ${pointerX}% ${pointerY}%, rgba(242, 101, 34, 0.11), transparent 55%)`;

  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(t);
  }, [copied]);

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (e.pointerType !== "mouse") return;
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    pointerX.set(((e.clientX - rect.left) / rect.width) * 100);
    pointerY.set(((e.clientY - rect.top) / rect.height) * 100);
  };

  const handleCopy = () => {
    onCopy(tab.raw);
    setCopied(true);
  };

  return (
    <section
      id="top"
      className="relative overflow-x-clip border-b border-white/[0.08]"
    >
      {/* Atmospheric architectural grid + whisper-quiet rust horizon */}
      <div
        aria-hidden="true"
        className="datum-grid pointer-events-none absolute inset-0"
      />
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -top-44 left-1/2 h-[520px] w-[980px] -translate-x-1/2 rounded-full bg-[radial-gradient(ellipse_at_center,rgba(242,101,34,0.10)_0%,rgba(242,101,34,0.02)_42%,transparent_72%)]"
      />

      <div className="relative mx-auto max-w-[1200px] px-5 pb-12 pt-10 sm:px-8 sm:pb-16 sm:pt-14 lg:pb-16 lg:pt-14">
        <div className="grid grid-cols-1 items-center gap-10 lg:grid-cols-12 lg:gap-10">
          {/* Left Editorial Column */}
          <div className="lg:col-span-6">
            <motion.div
              custom={0}
              initial="hidden"
              animate="visible"
              variants={heroLineVariants}
              className="inline-flex items-center gap-2 font-mono text-[10.5px] font-medium uppercase tracking-[0.13em] text-[#F26522] sm:text-[11px]"
            >
              <span className="h-[1px] w-4 shrink-0 bg-[#F26522]/70 sm:w-5" aria-hidden="true" />
              <span>{UI_COPY.hero.eyebrow[lang]}</span>
            </motion.div>

            <h1 className="mt-5 text-balance text-[clamp(2.2rem,5.2vw,4.35rem)] font-medium leading-[1.03] tracking-[-0.045em] text-[#F4F3EF]">
              <span className="block overflow-hidden pb-1">
                <motion.span
                  custom={0.07}
                  initial="hidden"
                  animate="visible"
                  variants={heroLineVariants}
                  className="block"
                >
                  {UI_COPY.hero.titleLine1[lang]}
                </motion.span>
              </span>
              <span className="block overflow-hidden pb-1 text-[#9B9AA2]">
                <motion.span
                  custom={0.14}
                  initial="hidden"
                  animate="visible"
                  variants={heroLineVariants}
                  className="block"
                >
                  {UI_COPY.hero.titleLine2[lang]}
                </motion.span>
              </span>
            </h1>

            <motion.p
              custom={0.22}
              initial="hidden"
              animate="visible"
              variants={heroLineVariants}
              className="mt-6 max-w-[49ch] text-[15.5px] leading-[1.62] text-[#9B9AA2] sm:text-[16.5px]"
            >
              {UI_COPY.hero.subtitle[lang]}
            </motion.p>

            <motion.div
              custom={0.28}
              initial="hidden"
              animate="visible"
              variants={heroLineVariants}
              className="mt-8 flex flex-wrap items-center gap-3"
            >
              <a
                href="#cli"
                className="pressable group inline-flex items-center gap-2 rounded-lg bg-[#F26522] px-4.5 py-2.5 text-[14px] font-semibold text-[#0B0B0D] hover:bg-[#FF7E42]"
              >
                <span>{UI_COPY.hero.primaryCta[lang]}</span>
                <ArrowRight className="h-4 w-4 transition-transform duration-200 ease-out group-hover:translate-x-0.5" />
              </a>
              <a
                href="#benchmarks"
                className="pressable inline-flex items-center rounded-lg border border-white/[0.13] bg-[#131317]/80 px-4.5 py-2.5 text-[14px] font-medium text-[#F4F3EF] hover:border-white/[0.28] hover:bg-[#18181D]"
              >
                {UI_COPY.hero.secondaryCta[lang]}
              </a>
            </motion.div>

            {/* Quiet inline proof ledger (no bordered badge soup) */}
            <motion.ul
              custom={0.34}
              initial="hidden"
              animate="visible"
              variants={heroLineVariants}
              className="mt-7 grid grid-cols-1 gap-x-5 gap-y-2 border-t border-white/[0.08] pt-4 text-[12px] text-[#9B9AA2] sm:flex sm:flex-wrap sm:items-center"
            >
              {UI_COPY.hero.proof.map((item) => (
                <li key={item.en} className="inline-flex items-center gap-2">
                  <span
                    className="h-1.5 w-1.5 rounded-full bg-[#2DD4BF]"
                    aria-hidden="true"
                  />
                  <span>{item[lang]}</span>
                </li>
              ))}
            </motion.ul>
          </div>

          {/* Right Signature Dual-Mode Code Monolith */}
          <motion.div
            initial={{ opacity: 0, y: 20, scale: 0.985 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            transition={{ duration: 0.62, delay: 0.16, ease: EASE_OUT }}
            className="lg:col-span-6"
          >
            <div
              onPointerMove={handlePointerMove}
              className="monolith-surface group relative overflow-hidden rounded-2xl"
            >
              {/* Pointer-reactive subtle specular sheen */}
              <motion.div
                aria-hidden="true"
                style={{ background: sheen }}
                className="pointer-events-none absolute inset-0 opacity-0 transition-opacity duration-300 group-hover:opacity-100"
              />

              {/* Chrome + shared-element tab switcher (single row even at 390px) */}
              <div className="relative flex flex-nowrap items-center justify-between gap-2 border-b border-white/[0.08] bg-white/[0.015] px-3 py-2.5 sm:px-4">
                <div className="flex min-w-0 items-center gap-3 sm:gap-4">
                  <div
                    className="hidden items-center gap-1.5 sm:flex"
                    aria-hidden="true"
                  >
                    <span className="h-2.5 w-2.5 rounded-full bg-white/[0.12]" />
                    <span className="h-2.5 w-2.5 rounded-full bg-white/[0.12]" />
                    <span className="h-2.5 w-2.5 rounded-full bg-white/[0.12]" />
                  </div>

                  <div
                    role="tablist"
                    aria-label="Engine mode"
                    className="flex items-center gap-0.5 rounded-lg bg-[#0B0B0D]/80 p-0.5 font-mono text-[11px] sm:gap-1 sm:text-[11.5px]"
                  >
                    {(["offload", "native"] as const).map((id) => {
                      const active = mode === id;
                      const info = CODE_TABS[id];
                      return (
                        <button
                          key={id}
                          role="tab"
                          type="button"
                          aria-selected={active}
                          onClick={() => {
                            setMode(id);
                            setCopied(false);
                          }}
                          className={cn(
                            "pressable relative z-10 flex cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 py-1 transition-colors sm:px-2.5",
                            active
                              ? "text-[#F4F3EF]"
                              : "text-[#66656E] hover:text-[#B9B8BF]",
                          )}
                        >
                          {active && (
                            <motion.span
                              layoutId="code-tab-bg"
                              transition={SPRING_INDICATOR}
                              className="absolute inset-0 -z-10 rounded-[6px] border border-white/[0.1] bg-[#1C1C22]"
                            />
                          )}
                          <span>{info.filename}</span>
                          <span
                            className={cn(
                              "hidden text-[10px] sm:inline",
                              active ? "text-[#F26522]" : "text-[#66656E]",
                            )}
                          >
                            {info.badge}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* Morphing Copy -> Check button (icon-only on narrow phones) */}
                <button
                  type="button"
                  onClick={handleCopy}
                  aria-label={UI_COPY.common.copy[lang]}
                  className="pressable inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-white/[0.1] bg-[#0B0B0D]/70 px-2 py-1 text-[11px] font-medium text-[#9B9AA2] hover:border-[#F26522]/50 hover:text-[#F4F3EF] sm:px-2.5"
                >
                  <AnimatePresence mode="wait" initial={false}>
                    {copied ? (
                      <motion.span
                        key="check"
                        initial={{ opacity: 0, scale: 0.7 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.7 }}
                        transition={SPRING_POP}
                        className="inline-flex items-center gap-1 text-[#2DD4BF]"
                      >
                        <Check className="h-3 w-3" />
                        <span className="hidden sm:inline">{UI_COPY.common.copied[lang]}</span>
                      </motion.span>
                    ) : (
                      <motion.span
                        key="copy"
                        initial={{ opacity: 0, scale: 0.7 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.7 }}
                        transition={SPRING_POP}
                        className="inline-flex items-center gap-1"
                      >
                        <Copy className="h-3 w-3" />
                        <span className="hidden sm:inline">{UI_COPY.common.copy[lang]}</span>
                      </motion.span>
                    )}
                  </AnimatePresence>
                </button>
              </div>

              {/* Code body — fits full snippets cleanly without shearing glyphs */}
              <div className="relative bg-[#08080A]/90">
                <div className="code-scroll overflow-x-auto px-3 py-4 sm:min-h-[468px] sm:px-4">
                  <AnimatePresence mode="wait" initial={false}>
                    <motion.pre
                      key={mode}
                      initial={{ opacity: 0, y: 6 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.2, ease: EASE_OUT }}
                      className="font-mono text-[9.1px] leading-[1.58] sm:text-[11.5px] sm:leading-[1.52]"
                    >
                      <code>
                        {tab.lines.map((tokens, lineIdx) => (
                          <div key={lineIdx} className="flex">
                            <span
                              aria-hidden="true"
                              className="mr-2.5 inline-block w-4 shrink-0 select-none text-right text-[#46454E] tabular-nums sm:mr-4 sm:w-5"
                            >
                              {lineIdx + 1}
                            </span>
                            <span className="whitespace-pre">
                              {tokens.length === 0 ? (
                                "\u00A0"
                              ) : (
                                tokens.map((tok, tokIdx) => (
                                  <span key={tokIdx} className={tok.cls}>
                                    {tok.text}
                                  </span>
                                ))
                              )}
                            </span>
                          </div>
                        ))}
                      </code>
                    </motion.pre>
                  </AnimatePresence>
                </div>
                {/* Whisper-quiet right-edge fade hint for narrow mobile viewports */}
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-y-0 right-0 w-4 bg-gradient-to-l from-[#08080A]/90 to-transparent sm:hidden"
                />
              </div>

              {/* Mode footer caption */}
              <div className="relative flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.08] bg-white/[0.015] px-4 py-2.5 text-[11px]">
                <AnimatePresence mode="wait" initial={false}>
                  <motion.span
                    key={`${mode}-${lang}-cap`}
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    exit={{ opacity: 0 }}
                    transition={{ duration: 0.16, ease: EASE_OUT }}
                    className="text-[#9B9AA2]"
                  >
                    {tab.caption[lang]}
                  </motion.span>
                </AnimatePresence>
                <span className="font-mono font-medium text-[#F26522] tabular-nums">
                  {tab.metric[lang]}
                </span>
              </div>
            </div>
          </motion.div>
        </div>
      </div>
    </section>
  );
}
