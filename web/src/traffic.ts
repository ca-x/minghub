export function rate(current: number | null, previous: number | null | undefined, seconds: number) {
  if (previous == null || current == null || current < previous || seconds <= 0 || seconds > 12) return null
  return (current - previous) / seconds
}
