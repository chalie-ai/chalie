export function blockPinchZoom(): void {
  for (const gesture of ['gesturestart', 'gesturechange']) {
    document.addEventListener(gesture, (event: Event) => event.preventDefault(), { passive: false });
  }
}