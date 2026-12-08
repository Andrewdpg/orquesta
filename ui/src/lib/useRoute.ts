import { useEffect, useRef, useState } from "react";
import { writeRoute, readRoute, type Route } from "./routes";

export function useRoute() {
  const [path, setPath] = useState<Route>(() => readRoute(window.location.hash));
  const hashActual = useRef(window.location.hash);

  useEffect(() => {
    const onValueChange = () => {
      hashActual.current = window.location.hash;
      setPath(readRoute(window.location.hash));
    };
    window.addEventListener("hashchange", onValueChange);
    return () => window.removeEventListener("hashchange", onValueChange);
  }, []);

  function go(r: Route) {
    const hash = writeRoute(r);
    if (window.location.hash === hash) {
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    } else {
      window.location.hash = hash;
    }
  }

  return { path, go };
}
