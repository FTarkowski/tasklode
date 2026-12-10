const retryDelays = [2000, 5000, 10_000] as const

export function retryDelay(failures: number): number {
  return retryDelays[Math.min(failures, retryDelays.length - 1)]
}

export function deferReload(dragging: boolean, pendingWrites: number, writeStarted = false): boolean {
  return dragging || pendingWrites > 0 || writeStarted
}
