import { ArrowUpRight } from "lucide-react";
import { motion } from "motion/react";
import { BrandMark } from "@/components/BrandMark";
import {
  BENCHMARKS_URL,
  DOCS_ARCH_URL,
  DOCS_PERF_URL,
  EXAMPLES_URL,
  GITHUB_URL,
  type Lang,
  UI_COPY,
} from "@/data/content";
import { EASE_OUT, VIEWPORT_ONCE } from "@/lib/motion";

interface FooterProps {
  lang: Lang;
}

export function Footer({ lang }: FooterProps) {
  return (
    <footer className="relative overflow-x-clip bg-[#08080A]">
      {/* Closing monumental CTA band */}
      <div className="relative border-b border-white/[0.07]">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-[280px] bg-[radial-gradient(ellipse_60%_80%_at_50%_100%,rgba(242,101,34,0.10),transparent_72%)]"
        />
        <motion.div
          initial={{ opacity: 0, y: 18 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={VIEWPORT_ONCE}
          transition={{ duration: 0.54, ease: EASE_OUT }}
          className="relative mx-auto max-w-[1200px] px-5 py-20 text-center sm:px-8 sm:py-28"
        >
          <div className="font-mono text-[11px] font-medium uppercase tracking-[0.16em] text-[#F26522]">
            {UI_COPY.closing.eyebrow[lang]}
          </div>
          <h2 className="mx-auto mt-4 max-w-3xl text-[clamp(2rem,4.6vw,3.5rem)] font-medium leading-[1.06] tracking-[-0.04em] text-[#F4F3EF]">
            <span className="block">{UI_COPY.closing.title[lang]}</span>
            <span className="block text-[#9B9AA2]">
              {UI_COPY.closing.titleLine2[lang]}
            </span>
          </h2>
          <p className="mx-auto mt-4 max-w-xl text-[15px] leading-[1.65] text-[#9B9AA2]">
            {UI_COPY.closing.subtitle[lang]}
          </p>

          <div className="mt-8 flex flex-wrap items-center justify-center gap-3">
            <a
              href={GITHUB_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="pressable inline-flex items-center gap-1.5 rounded-lg bg-[#F4F3EF] px-5 py-2.5 text-[14px] font-semibold text-[#0B0B0D] hover:bg-white"
            >
              <span>{UI_COPY.closing.github[lang]}</span>
              <ArrowUpRight className="h-4 w-4" />
            </a>
            <a
              href={DOCS_ARCH_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="pressable inline-flex items-center gap-1.5 rounded-lg border border-white/[0.14] bg-[#131317] px-5 py-2.5 text-[14px] font-medium text-[#F4F3EF] hover:border-white/[0.28]"
            >
              <span>{UI_COPY.closing.arch[lang]}</span>
            </a>
          </div>
        </motion.div>
      </div>

      {/* Bottom Legal & Reference Strip */}
      <div className="mx-auto flex max-w-[1200px] flex-col items-start justify-between gap-6 px-5 py-9 text-[12px] text-[#7E7D86] sm:flex-row sm:items-center sm:px-8">
        <div>
          <div className="flex items-center gap-2.5">
            <BrandMark />
            <span className="font-mono text-[11px] text-[#66656E]">
              · MIT License
            </span>
          </div>
          <p className="mt-2 max-w-md leading-relaxed">
            {UI_COPY.closing.disclaimer[lang]}
          </p>
        </div>

        <nav
          aria-label="Footer links"
          className="flex flex-wrap items-center gap-x-6 gap-y-2 text-[12.5px]"
        >
          <a
            href={GITHUB_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="text-[#9B9AA2] transition-colors hover:text-[#F4F3EF]"
          >
            GitHub
          </a>
          <a
            href={BENCHMARKS_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="text-[#9B9AA2] transition-colors hover:text-[#F4F3EF]"
          >
            {UI_COPY.common.benchJsons[lang]}
          </a>
          <a
            href={DOCS_PERF_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="text-[#9B9AA2] transition-colors hover:text-[#F4F3EF]"
          >
            {UI_COPY.common.perfAnalysis[lang]}
          </a>
          <a
            href={EXAMPLES_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="text-[#9B9AA2] transition-colors hover:text-[#F4F3EF]"
          >
            {UI_COPY.common.examples[lang]}
          </a>
        </nav>
      </div>
    </footer>
  );
}
