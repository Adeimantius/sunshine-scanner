import { freshnessLines, freshnessStrength } from "./dashboard";
import type { MeasureFamily } from "./types";

/**
 * A small shape that tells the three families of figure apart without relying on colour:
 * a solid square for completed sales, an open circle for asking-side figures (not yet sold),
 * and a half-tone diamond for benchmark indexes. The family is always named in words beside it.
 */
export function FamilyMark({ family }: { family: MeasureFamily }) {
  return (
    <svg class={`family-mark family-${family}`} width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" focusable="false">
      {family === "benchmark" ? (
        <path d="M7 1.5 12.5 7 7 12.5 1.5 7Z" />
      ) : family === "asking" ? (
        <circle cx="7" cy="7" r="5" />
      ) : (
        <rect x="2" y="2" width="10" height="10" />
      )}
    </svg>
  );
}

/**
 * Three water lines, borrowed from the logo. Fresh data shows all three at full strength; the
 * mark loses lines and fades as the data ages (PRD 6.8). It reinforces the written grade next to
 * it and is never the only signal.
 */
export function FreshnessMark({ grade, ageDays }: { grade: string; ageDays: number }) {
  const lines = freshnessLines(grade);
  return (
    <svg
      class="fresh-mark"
      width="22"
      height="14"
      viewBox="0 0 22 14"
      aria-hidden="true"
      focusable="false"
      opacity={freshnessStrength(ageDays)}
    >
      {[0, 1, 2].map((i) => (
        <path key={i} class={i < lines ? "on" : "off"} d={`M1 ${3 + i * 4.2} q 2.5 -2.2 5 0 t 5 0 t 5 0 t 5 0`} />
      ))}
    </svg>
  );
}
