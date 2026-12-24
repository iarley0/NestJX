import { Check } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { EASE_OUT } from "@/lib/motion";

interface ToastProps {
  message: string | null;
}

export function Toast({ message }: ToastProps) {
  return (
    <div
      aria-live="polite"
      aria-atomic="true"
      className="pointer-events-none fixed bottom-5 right-5 z-50"
    >
      <AnimatePresence>
        {message && (
          <motion.div
            key={message}
            initial={{ opacity: 0, y: 10, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.97 }}
            transition={{ duration: 0.2, ease: EASE_OUT }}
            style={{ transformOrigin: "bottom right" }}
            className="flex items-center gap-2 rounded-lg border border-[#2DD4BF]/30 bg-[#131317]/95 px-3.5 py-2.5 text-[12px] font-medium text-[#E4E3DF] shadow-[0_16px_40px_-12px_rgba(0,0,0,0.9)] backdrop-blur-xl"
          >
            <span className="flex h-4 w-4 items-center justify-center rounded-full bg-[#2DD4BF]/15 text-[#2DD4BF]">
              <Check className="h-2.5 w-2.5 stroke-[2.75]" />
            </span>
            <span>{message}</span>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
