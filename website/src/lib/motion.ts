import type { Transition, Variants } from "motion/react";

/**
 * Shared motion tokens following Emil Kowalski's design engineering rules:
 * - Strong custom ease-out for entrances & UI responses (never default `ease` or `ease-in`).
 * - Quint ease-in-out for purposeful on-screen sliding movement.
 * - Drawer curve for sheets and mobile menus.
 * - Snappy critically-damped spring for shared-element `layoutId` indicators.
 */
export const EASE_OUT = [0.23, 1, 0.32, 1] as const;
export const EASE_IN_OUT = [0.77, 0, 0.175, 1] as const;
export const EASE_DRAWER = [0.32, 0.72, 0, 1] as const;

export const SPRING_INDICATOR: Transition = {
  type: "spring",
  stiffness: 460,
  damping: 38,
  mass: 0.75,
};

export const SPRING_POP: Transition = {
  type: "spring",
  stiffness: 520,
  damping: 34,
  mass: 0.65,
};

export const T_FAST: Transition = {
  duration: 0.18,
  ease: EASE_OUT,
};

export const T_MEDIUM: Transition = {
  duration: 0.34,
  ease: EASE_OUT,
};

export const T_REVEAL: Transition = {
  duration: 0.56,
  ease: EASE_OUT,
};

export const T_BAR: Transition = {
  duration: 0.52,
  ease: EASE_OUT,
};

export const VIEWPORT_ONCE = {
  once: true,
  amount: 0.22,
} as const;

/** Masked optical line entrance used strictly in the hero choreography. */
export const heroLineVariants: Variants = {
  hidden: { opacity: 0, y: 20 },
  visible: (delay: number) => ({
    opacity: 1,
    y: 0,
    transition: {
      duration: 0.58,
      delay,
      ease: EASE_OUT,
    },
  }),
};

export const sectionRevealVariants: Variants = {
  hidden: { opacity: 0, y: 16 },
  visible: {
    opacity: 1,
    y: 0,
    transition: {
      duration: 0.5,
      ease: EASE_OUT,
    },
  },
};
