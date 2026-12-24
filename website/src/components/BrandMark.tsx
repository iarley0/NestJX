import { SITE_VERSION } from "@/data/content";
import { cn } from "@/lib/utils";

interface BrandMarkProps {
  className?: string;
  showWordmark?: boolean;
  showVersion?: boolean;
}

export function BrandMark({
  className,
  showWordmark = true,
  showVersion = false,
}: BrandMarkProps) {
  return (
    <span className={cn("inline-flex items-center gap-2.5", className)}>
      <svg
        className="h-[19px] w-[28px] shrink-0"
        viewBox="0 0 36 24"
        fill="none"
        aria-hidden="true"
      >
        <path
          d="M10.8 3H14.6V14.2C14.6 18.6 11.7 21 7.1 21C4.5 21 2.4 20.1 1 18.6L3.4 15.9C4.4 16.9 5.5 17.5 7 17.5C9.4 17.5 10.8 16.2 10.8 13.7V3Z"
          fill="#F26522"
        />
        <path
          d="M18.2 3H22.6L26.5 9.1L30.4 3H34.8L28.8 11.8L35.2 21H30.7L26.5 14.5L22.3 21H17.8L24.2 11.8L18.2 3Z"
          fill="#F26522"
        />
      </svg>
      {showWordmark && (
        <span className="text-[15px] font-semibold tracking-[-0.025em] text-[#F4F3EF]">
          NestJX
        </span>
      )}
      {showVersion && (
        <span className="hidden rounded border border-white/10 bg-white/[0.03] px-1.5 py-0.5 font-mono text-[10.5px] font-medium text-[#9B9AA2] sm:inline-block">
          v{SITE_VERSION}
        </span>
      )}
    </span>
  );
}
