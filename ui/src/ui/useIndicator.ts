import { useLayoutEffect, type RefObject } from "react";

/// Sets --ind-x, --ind-y, --ind-w and --ind-h on the container from the selected child, so a CSS ::after can slide under it.
/// Re-measures on resize; the container needs `position: relative` and the `.slider` class.
export function useIndicator(ref: RefObject<HTMLElement | null>, selector: string, key: unknown) {
  useLayoutEffect(() => {
    const box = ref.current;
    if (!box) return;
    const place = () => {
      const on = box.querySelector<HTMLElement>(selector);
      if (!on) return;
      box.style.setProperty("--ind-x", `${on.offsetLeft}px`);
      box.style.setProperty("--ind-w", `${on.offsetWidth}px`);
      box.style.setProperty("--ind-y", `${on.offsetTop}px`);
      box.style.setProperty("--ind-h", `${on.offsetHeight}px`);
      box.classList.add("slider-ready");
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(box);
    return () => ro.disconnect();
  }, [ref, selector, key]);
}
