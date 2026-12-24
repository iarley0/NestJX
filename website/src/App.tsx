import { MotionConfig } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { BenchmarkLab } from "@/components/BenchmarkLab";
import { CliAndCrates } from "@/components/CliAndCrates";
import { EdgePipeline } from "@/components/EdgePipeline";
import { Footer } from "@/components/Footer";
import { Header } from "@/components/Header";
import { Hero } from "@/components/Hero";
import { MetricStrip } from "@/components/MetricStrip";
import { ModeComparison } from "@/components/ModeComparison";
import { Toast } from "@/components/Toast";
import { type Lang, UI_COPY } from "@/data/content";

export function App() {
  const [lang, setLang] = useState<Lang>("en");
  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const showToast = useCallback((message: string) => {
    setToastMsg(message);
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
    }
    timerRef.current = window.setTimeout(() => {
      setToastMsg(null);
      timerRef.current = null;
    }, 2000);
  }, []);

  const handleCopy = useCallback(
    (value: string) => {
      const done = () => showToast(UI_COPY.common.toastCopied[lang]);
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(value).then(done).catch(() => {
          fallbackCopy(value);
          done();
        });
      } else {
        fallbackCopy(value);
        done();
      }
    },
    [lang, showToast],
  );

  return (
    <MotionConfig reducedMotion="user">
      <div className="relative min-h-screen bg-[#0B0B0D] text-[#F4F3EF]">
        {/* Static subtle grain texture overlay */}
        <div
          aria-hidden="true"
          className="foundry-grain pointer-events-none fixed inset-0 z-50"
        />

        <Header lang={lang} onLangChange={setLang} />

        <main>
          <Hero lang={lang} onCopy={handleCopy} />
          <MetricStrip lang={lang} />
          <BenchmarkLab lang={lang} />
          <EdgePipeline lang={lang} />
          <ModeComparison lang={lang} />
          <CliAndCrates lang={lang} onCopy={handleCopy} />
        </main>

        <Footer lang={lang} />
        <Toast message={toastMsg} />
      </div>
    </MotionConfig>
  );
}

function fallbackCopy(value: string) {
  const ta = document.createElement("textarea");
  ta.value = value;
  ta.style.position = "fixed";
  ta.style.opacity = "0";
  document.body.appendChild(ta);
  ta.select();
  try {
    document.execCommand("copy");
  } catch {
    // ignore clipboard fallback failure in restricted contexts
  }
  document.body.removeChild(ta);
}

export default App;
