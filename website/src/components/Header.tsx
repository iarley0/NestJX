import { Menu, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { BrandMark } from "@/components/BrandMark";
import { GITHUB_URL, type Lang, UI_COPY } from "@/data/content";
import { EASE_DRAWER, EASE_OUT, SPRING_INDICATOR } from "@/lib/motion";
import { cn } from "@/lib/utils";

interface HeaderProps {
  lang: Lang;
  onLangChange: (lang: Lang) => void;
}

const NAV_ITEMS = [
  { id: "top", key: "modes" as const },
  { id: "benchmarks", key: "benchmarks" as const },
  { id: "pipeline", key: "pipeline" as const },
  { id: "cli", key: "cli" as const },
];

export function Header({ lang, onLangChange }: HeaderProps) {
  const [scrolled, setScrolled] = useState(false);
  const [activeId, setActiveId] = useState("top");
  const [mobileOpen, setMobileOpen] = useState(false);

  useEffect(() => {
    const onScroll = () => {
      setScrolled(window.scrollY > 18);

      const scrollMid = window.scrollY + 180;
      let current = "top";
      for (const item of NAV_ITEMS) {
        const el = document.getElementById(item.id);
        if (el && el.offsetTop <= scrollMid) {
          current = item.id;
        }
      }
      setActiveId(current);
    };

    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, []);

  useEffect(() => {
    if (!mobileOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMobileOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mobileOpen]);

  return (
    <header
      className={cn(
        "sticky top-0 z-40 transition-colors duration-200",
        scrolled
          ? "border-b border-white/[0.08] bg-[#0B0B0D]/82 backdrop-blur-xl"
          : "border-b border-transparent bg-[#0B0B0D]/40 backdrop-blur-md",
      )}
    >
      <div className="mx-auto flex h-14 max-w-[1200px] items-center justify-between px-5 sm:px-8">
        <a
          href="#top"
          className="pressable inline-flex items-center rounded-md py-1 focus-visible:outline-2 focus-visible:outline-offset-4"
        >
          <BrandMark showVersion />
        </a>

        <nav
          aria-label="Primary navigation"
          className="hidden items-center gap-1 md:flex"
        >
          {NAV_ITEMS.map((item) => {
            const isActive = activeId === item.id;
            return (
              <a
                key={item.id}
                href={`#${item.id}`}
                className={cn(
                  "relative px-3 py-1.5 text-[13px] font-medium transition-colors duration-150",
                  isActive
                    ? "text-[#F4F3EF]"
                    : "text-[#9B9AA2] hover:text-[#F4F3EF]",
                )}
              >
                {UI_COPY.nav[item.key][lang]}
                {isActive && (
                  <motion.span
                    layoutId="nav-active-line"
                    transition={SPRING_INDICATOR}
                    className="absolute inset-x-3 -bottom-[11px] h-[1.5px] bg-[#F26522]"
                  />
                )}
              </a>
            );
          })}
        </nav>

        <div className="flex items-center gap-2">
          {/* Segmented EN/PT switcher with shared-element thumb */}
          <div
            role="group"
            aria-label="Language"
            className="relative flex items-center rounded-lg border border-white/[0.09] bg-[#131317] p-0.5 text-[11px] font-medium"
          >
            {(["en", "pt"] as const).map((code) => {
              const selected = lang === code;
              return (
                <button
                  key={code}
                  type="button"
                  aria-pressed={selected}
                  onClick={() => onLangChange(code)}
                  className={cn(
                    "pressable relative z-10 cursor-pointer rounded-[6px] px-2.5 py-1 uppercase tracking-wide",
                    selected
                      ? "text-[#0B0B0D]"
                      : "text-[#9B9AA2] hover:text-[#F4F3EF]",
                  )}
                >
                  {selected && (
                    <motion.span
                      layoutId="lang-pill"
                      transition={SPRING_INDICATOR}
                      className="absolute inset-0 -z-10 rounded-[6px] bg-[#F4F3EF]"
                    />
                  )}
                  {code}
                </button>
              );
            })}
          </div>

          <a
            href={GITHUB_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="pressable hidden items-center gap-1.5 rounded-lg border border-white/[0.11] bg-[#131317] px-3 py-1.5 text-[12px] font-medium text-[#E4E3DF] hover:border-white/[0.24] hover:text-white sm:inline-flex"
          >
            <svg
              className="h-3.5 w-3.5"
              viewBox="0 0 24 24"
              fill="currentColor"
              aria-hidden="true"
            >
              <path d="M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.57.1.78-.25.78-.55v-2.02c-3.2.7-3.87-1.36-3.87-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.68 0-1.26.45-2.29 1.19-3.1-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a11.06 11.06 0 0 1 5.79 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.11 3.05.74.81 1.19 1.84 1.19 3.1 0 4.41-2.69 5.39-5.26 5.67.41.36.78 1.07.78 2.15v3.19c0 .31.21.66.79.55A11.51 11.51 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z" />
            </svg>
            <span>GitHub</span>
          </a>

          <a
            href="#cli"
            className="pressable hidden rounded-lg bg-[#F26522] px-3 py-1.5 text-[12px] font-semibold text-[#0B0B0D] hover:bg-[#FF7E42] sm:inline-flex"
          >
            {UI_COPY.nav.cta[lang]}
          </a>

          <button
            type="button"
            aria-label="Toggle navigation menu"
            aria-expanded={mobileOpen}
            onClick={() => setMobileOpen((prev) => !prev)}
            className="pressable inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/[0.1] bg-[#131317] text-[#E4E3DF] md:hidden"
          >
            {mobileOpen ? <X className="h-4 w-4" /> : <Menu className="h-4 w-4" />}
          </button>
        </div>
      </div>

      {/* Mobile sheet drawer using drawer bezier */}
      <AnimatePresence>
        {mobileOpen && (
          <motion.div
            initial={{ opacity: 0, y: -8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: 0.24, ease: EASE_DRAWER }}
            className="border-t border-white/[0.08] bg-[#0F0F12]/96 px-5 pb-5 pt-3 backdrop-blur-xl md:hidden"
          >
            <div className="flex flex-col gap-1">
              {NAV_ITEMS.map((item, idx) => (
                <motion.a
                  key={item.id}
                  href={`#${item.id}`}
                  onClick={() => setMobileOpen(false)}
                  initial={{ opacity: 0, x: -6 }}
                  animate={{ opacity: 1, x: 0 }}
                  transition={{
                    duration: 0.2,
                    delay: idx * 0.03,
                    ease: EASE_OUT,
                  }}
                  className="rounded-lg px-2 py-2.5 text-[15px] font-medium text-[#E4E3DF] hover:bg-white/[0.04]"
                >
                  {UI_COPY.nav[item.key][lang]}
                </motion.a>
              ))}
              <div className="mt-2 flex items-center gap-2 border-t border-white/[0.07] pt-3">
                <a
                  href={GITHUB_URL}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="pressable inline-flex flex-1 items-center justify-center rounded-lg border border-white/[0.12] bg-[#16161A] px-3 py-2 text-[13px] font-medium text-[#F4F3EF]"
                >
                  GitHub
                </a>
                <a
                  href="#cli"
                  onClick={() => setMobileOpen(false)}
                  className="pressable inline-flex flex-1 items-center justify-center rounded-lg bg-[#F26522] px-3 py-2 text-[13px] font-semibold text-[#0B0B0D]"
                >
                  {UI_COPY.nav.cta[lang]}
                </a>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </header>
  );
}
