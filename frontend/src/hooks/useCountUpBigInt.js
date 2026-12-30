import { useEffect, useRef, useState } from 'react';

const DEFAULT_DURATION_MS = 320;

function prefersReducedMotion() {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

/**
 * Visually interpolates between integer values without converting money to
 * floating point. On first render it returns the exact target immediately;
 * later changes ease toward the new target.
 */
export default function useCountUpBigInt(target, duration = DEFAULT_DURATION_MS) {
  const targetValue = typeof target === 'bigint' ? target : BigInt(target);
  const [display, setDisplay] = useState(targetValue);
  const displayRef = useRef(targetValue);

  useEffect(() => {
    if (targetValue === displayRef.current) return undefined;

    if (prefersReducedMotion()) {
      displayRef.current = targetValue;
      setDisplay(targetValue);
      return undefined;
    }

    const start = displayRef.current;
    const delta = targetValue - start;
    const startTime = performance.now();
    let frameId;

    function step(now) {
      const progress = Math.min((now - startTime) / duration, 1);
      const eased = 1 - (1 - progress) ** 3;
      const next =
        progress === 1
          ? targetValue
          : start +
            (delta * BigInt(Math.round(eased * 1_000_000))) / 1_000_000n;

      displayRef.current = next;
      setDisplay(next);

      if (progress < 1) {
        frameId = requestAnimationFrame(step);
      }
    }

    frameId = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frameId);
  }, [duration, targetValue]);

  return display;
}
