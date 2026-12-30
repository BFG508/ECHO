function formatPart(value: number, unit: string): string {
  return `${value} ${unit}${value === 1 ? '' : 's'}`;
}

export function formatRemaining(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  if (safe < 60) return formatPart(safe, 'second');
  const minutes = Math.floor(safe / 60);
  if (minutes < 60) return `${formatPart(minutes, 'minute')} ${formatPart(safe % 60, 'second')}`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${formatPart(hours, 'hour')} ${formatPart(minutes % 60, 'minute')}`;
  const days = Math.floor(hours / 24);
  return `${formatPart(days, 'day')} ${formatPart(hours % 24, 'hour')}`;
}

export function startCountdown(
  element: HTMLElement,
  expiresAtSeconds: number,
  onTick: (remainingSeconds: number) => void = () => undefined,
): () => void {
  const render = (): number => {
    const remaining = Math.max(0, expiresAtSeconds - Math.floor(Date.now() / 1000));
    element.textContent = remaining === 0 ? 'Expired' : formatRemaining(remaining);
    onTick(remaining);
    return remaining;
  };

  if (render() === 0) {
    return () => undefined;
  }

  let stopped = false;
  const timer = globalThis.setInterval(() => {
    if (stopped || !element.isConnected) {
      stopped = true;
      globalThis.clearInterval(timer);
      return;
    }
    if (render() === 0) {
      stopped = true;
      globalThis.clearInterval(timer);
    }
  }, 1000);

  return () => {
    if (!stopped) {
      stopped = true;
      globalThis.clearInterval(timer);
    }
  };
}
