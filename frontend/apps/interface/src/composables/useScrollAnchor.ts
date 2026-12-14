import { onBeforeUnmount, watch } from 'vue';
import type { Ref } from 'vue';

const PINNED_SLACK_PX = 4;

export function useScrollAnchor(
  scroller: Ref<HTMLElement | null>,
  content: Ref<HTMLElement | null>,
  itemSelector: string,
  onSettled: () => void = () => {},
): void {
  let pinned = true;
  let anchor: HTMLElement | null = null;
  let anchorTop = 0;
  let observer: ResizeObserver | null = null;
  let placedTop = -1;

  function offsetOf(el: HTMLElement, box: HTMLElement): number {
    return el.getBoundingClientRect().top - box.getBoundingClientRect().top;
  }

  function record(): void {
    const box = scroller.value;
    if (!box) return;
    pinned = box.scrollHeight - box.scrollTop - box.clientHeight <= PINNED_SLACK_PX;
    const view = box.getBoundingClientRect();
    const line = view.top + view.height / 3;
    const items = Array.from(box.querySelectorAll<HTMLElement>(itemSelector));
    anchor = items.find((el) => {
      const rect = el.getBoundingClientRect();
      return rect.top <= line && rect.bottom > line;
    }) ?? items.find((el) => el.getBoundingClientRect().top >= view.top - 1) ?? null;
    anchorTop = anchor ? offsetOf(anchor, box) : 0;
  }

  function onScroll(): void {
    if (scroller.value?.scrollTop !== placedTop) record();
  }

  function restore(): void {
    const box = scroller.value;
    if (!box) return;
    if (pinned) {
      box.scrollTop = box.scrollHeight;
    } else if (anchor?.isConnected) {
      box.scrollTop += offsetOf(anchor, box) - anchorTop;
    }
    placedTop = box.scrollTop;
    record();
    onSettled();
  }

  const stop = watch(
    [scroller, content],
    ([box, inner], [oldBox]) => {
      oldBox?.removeEventListener('scroll', onScroll);
      observer?.disconnect();
      observer = null;
      if (!box || !inner) return;
      pinned = true;
      placedTop = -1;
      box.addEventListener('scroll', onScroll, { passive: true });
      observer = new ResizeObserver(restore);
      observer.observe(inner);
    },
    { flush: 'post', immediate: true },
  );

  onBeforeUnmount(() => {
    stop();
    scroller.value?.removeEventListener('scroll', onScroll);
    observer?.disconnect();
  });
}
