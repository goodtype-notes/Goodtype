export function endGesture<T>(
  eventType: string,
  start: T,
  next: T,
  equal: (start: T, next: T) => boolean = (start, next) => start === next,
) {
  if (eventType !== "pointerup") return { kind: "revert", value: start } as const;
  if (equal(start, next)) return { kind: "none", value: start } as const;
  return { kind: "commit", value: next } as const;
}
