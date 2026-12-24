import { animate, motion, useInView, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { type Lang, UI_COPY } from "@/data/content";
import { EASE_OUT, VIEWPORT_ONCE } from "@/lib/motion";

interface MetricStripProps {
  lang: Lang;
}

interface CounterProps {
  target: number;
  decimals: number;
  suffix: string;
  lang: Lang;
}

function TabularCounter({ target, decimals, suffix, lang }: CounterProps) {
  const ref = useRef<HTMLSpanElement>(null);
  const inView = useInView(ref, { once: true, amount: 0.4 });
  const reduceMotion = useReducedMotion();
  const [value, setValue] = useState(0);

  useEffect(() => {
    if (!inView) return;
    if (reduceMotion) {
      setValue(target);
      return;
    }
    const controls = animate(0, target, {
      duration: 0.85,
      ease: EASE_OUT,
      onUpdate: (latest) => setValue(latest),
    });
    return () => controls.stop();
  }, [inView, reduceMotion, target]);

  const locale = lang === "pt" ? "pt-BR" : "en-US";
  const formatted = new Intl.NumberFormat(locale, {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  }).format(inView ? value : 0);

  return (
    <span ref={ref} className="tabular-nums">
      {formatted}
      {suffix}
    </span>
  );
}

export function MetricStrip({ lang }: MetricStripProps) {
  return (
    <section
      aria-label="Key verified metrics"
      className="border-b border-white/[0.08] bg-[#0E0E11]"
    >
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <div className="grid grid-cols-2 lg:grid-cols-4">
          {UI_COPY.metrics.map((m, idx) => (
            <motion.div
              key={m.label.en}
              initial={{ opacity: 0, y: 12 }}
              whileInView={{ opacity: 1, y: 0 }}
              viewport={VIEWPORT_ONCE}
              transition={{
                duration: 0.42,
                delay: idx * 0.055,
                ease: EASE_OUT,
              }}
              className={`py-6 sm:py-7 ${
                idx % 2 === 1 ? "border-l border-white/[0.07] pl-5 sm:pl-7" : "pr-5"
              } ${
                idx >= 2 ? "border-t border-white/[0.07] lg:border-t-0" : ""
              } ${idx >= 2 ? "lg:border-l lg:border-white/[0.07] lg:pl-7" : ""} ${
                idx === 0 ? "lg:pl-0" : ""
              }`}
            >
              <div className="flex items-baseline gap-1.5">
                <span className="text-[clamp(1.75rem,3vw,2.5rem)] font-medium leading-none tracking-[-0.04em] text-[#F4F3EF]">
                  <TabularCounter
                    target={m.value}
                    decimals={m.decimals}
                    suffix={m.suffix}
                    lang={lang}
                  />
                </span>
                <span className="font-mono text-[12px] font-medium text-[#F26522]">
                  {m.unit}
                </span>
              </div>
              <div className="mt-2.5 text-[13px] font-medium text-[#E4E3DF]">
                {m.label[lang]}
              </div>
              <div className="mt-0.5 font-mono text-[11px] text-[#66656E]">
                {m.detail[lang]}
              </div>
            </motion.div>
          ))}
        </div>
      </div>
    </section>
  );
}
