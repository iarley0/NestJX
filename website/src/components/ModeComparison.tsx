import { AlertCircle, Check } from "lucide-react";
import { motion } from "motion/react";
import { type Lang, UI_COPY } from "@/data/content";
import { EASE_OUT, VIEWPORT_ONCE } from "@/lib/motion";

interface ModeComparisonProps {
  lang: Lang;
}

export function ModeComparison({ lang }: ModeComparisonProps) {
  const modes = [
    { data: UI_COPY.comparison.offload, accent: "border-t-[#B86A35]" },
    { data: UI_COPY.comparison.native, accent: "border-t-[#F26522]" },
  ];

  return (
    <section className="border-b border-white/[0.08] bg-[#0D0D10] py-20 sm:py-24">
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <motion.div
          initial={{ opacity: 0, y: 16 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.48, ease: EASE_OUT }}
          className="max-w-2xl"
        >
          <div className="flex items-center gap-3 font-mono text-[11px] font-medium uppercase tracking-[0.14em]">
            <span className="text-[#66656E]">{UI_COPY.comparison.index}</span>
            <span className="text-[#F26522]">
              {UI_COPY.comparison.eyebrow[lang]}
            </span>
          </div>
          <h2 className="mt-3 text-[clamp(1.85rem,3.6vw,2.75rem)] font-medium leading-[1.08] tracking-[-0.035em] text-[#F4F3EF]">
            {UI_COPY.comparison.title[lang]}
          </h2>
          <p className="mt-3 text-[15px] leading-[1.65] text-[#9B9AA2]">
            {UI_COPY.comparison.subtitle[lang]}
          </p>
        </motion.div>

        <div className="mt-10 grid grid-cols-1 gap-6 lg:grid-cols-2">
          {modes.map(({ data, accent }, idx) => (
            <motion.article
              key={data.tag}
              initial={{ opacity: 0, y: 16 }}
              whileInView={{ opacity: 1, y: 0 }}
              viewport={VIEWPORT_ONCE}
              transition={{
                duration: 0.48,
                delay: idx * 0.08,
                ease: EASE_OUT,
              }}
              className={`monolith-surface flex flex-col justify-between rounded-2xl border-t-2 p-6 sm:p-7 ${accent}`}
            >
              <div>
                <div className="font-mono text-[11px] font-medium uppercase tracking-[0.12em] text-[#F26522]">
                  {data.tag}
                </div>
                <h3 className="mt-3 text-[24px] font-medium tracking-[-0.03em] text-[#F4F3EF]">
                  {data.title[lang]}
                </h3>
                <p className="mt-2.5 text-[14.5px] leading-[1.65] text-[#9B9AA2]">
                  {data.summary[lang]}
                </p>

                <div className="mt-6 border-t border-white/[0.07] pt-5">
                  <div className="font-mono text-[10.5px] uppercase tracking-[0.1em] text-[#66656E]">
                    {data.bestForLabel[lang]}
                  </div>
                  <ul className="mt-3 space-y-2.5">
                    {data.bestFor.map((item) => (
                      <li
                        key={item.en}
                        className="flex items-start gap-2.5 text-[13.5px] leading-[1.58] text-[#D9D8D3]"
                      >
                        <Check className="mt-1 h-3.5 w-3.5 shrink-0 text-[#2DD4BF]" />
                        <span>{item[lang]}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              </div>

              <div className="mt-6 flex items-start gap-2.5 rounded-xl border border-white/[0.07] bg-[#0B0B0D]/80 p-3.5 text-[12.5px] leading-[1.58] text-[#9B9AA2]">
                <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#EAB308]" />
                <div>
                  <span className="font-medium text-[#E4E3DF]">
                    {data.caveatLabel[lang]}:{" "}
                  </span>
                  <span>{data.caveat[lang]}</span>
                </div>
              </div>
            </motion.article>
          ))}
        </div>
      </div>
    </section>
  );
}
