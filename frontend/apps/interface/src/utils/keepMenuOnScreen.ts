export function keepMenuOnScreen(menu: HTMLElement | null): void {
  if (!menu) return;
  menu.style.left = '0px';
  const rect = menu.getBoundingClientRect();
  const overflow = Math.ceil(rect.right) - (window.innerWidth - 8);
  if (overflow > 0) menu.style.left = `${-overflow}px`;
}