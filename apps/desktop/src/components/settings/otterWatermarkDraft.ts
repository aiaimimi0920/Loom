export type Watermark = { enabled: boolean; pattern: string; position: number; angle: number; step: [number, number]; size: number; rgb: number; opacity: number };

// Badge placement does not use angle or spacing. Preserve valid tile edits, but
// do not trap the user behind an invisible empty/out-of-range tile input.
export function withPlacement(draft: Watermark, baseline: Watermark, position: number): Watermark {
  if (position === 0) return { ...draft, position };
  const valid = (value: number, min: number, max: number) => Number.isInteger(value) && value >= min && value <= max;
  return {
    ...draft, position,
    angle: valid(draft.angle, -45, 45) ? draft.angle : baseline.angle,
    step: [
      valid(draft.step[0], 48, 1_000_000) ? draft.step[0] : baseline.step[0],
      valid(draft.step[1], 48, 1_000_000) ? draft.step[1] : baseline.step[1],
    ],
  };
}
