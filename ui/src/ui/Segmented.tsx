import { useRef, type HTMLAttributes } from "react";
import { useIndicator } from "./useIndicator";

/// A group of buttons where one is chosen: a pill slides behind the chosen one.
/// `selected` is anything that changes when the choice changes; the chosen button carries aria-pressed or `.on`.
export function Segmented({ selected, className, children, ...rest }: { selected: unknown } & HTMLAttributes<HTMLDivElement>) {
  const ref = useRef<HTMLDivElement>(null);
  useIndicator(ref, '[aria-pressed="true"], .on', selected);
  return (
    <div ref={ref} className={`${className ?? ""} slider-pill`} {...rest}>
      {children}
    </div>
  );
}
