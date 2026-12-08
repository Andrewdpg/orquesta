export type Route =
  | { route: "home" }
  | { route: "project"; project: string; module?: string }
  | { route: "settings"; project: string }
  | { route: "templates"; project: string }
  | { route: "template"; project: string; kind: "intent" | "journey"; name: string }
  | { route: "job"; project: string; job: string; plan: boolean }
  | { route: "journey"; project: string; job: string }
  | { route: "releases" }
  | { route: "providers" };

const HOME: Route = { route: "home" };
const enc = encodeURIComponent;

export function writeRoute(r: Route): string {
  switch (r.route) {
    case "home":
      return "#/";
    case "releases":
      return "#/releases";
    case "providers":
      return "#/providers";
    case "project":
      return `#/p/${enc(r.project)}${r.module ? `?module=${enc(r.module)}` : ""}`;
    case "settings":
      return `#/p/${enc(r.project)}/settings`;
    case "templates":
      return `#/p/${enc(r.project)}/templates`;
    case "template":
      return `#/p/${enc(r.project)}/templates/${r.kind}/${enc(r.name)}`;
    case "journey":
      return `#/p/${enc(r.project)}/t/${enc(r.job)}/journey`;
    case "job":
      return `#/p/${enc(r.project)}/t/${enc(r.job)}${r.plan ? "/plan" : ""}`;
  }
}

export function readRoute(hash: string): Route {
  try {
    const [pathPart, queryString = ""] = hash.replace(/^#\/?/, "").split("?");
    const parts = pathPart.split("/").map(decodeURIComponent);
    if (parts[0] === "releases") return { route: "releases" };
    if (parts[0] === "providers") return { route: "providers" };
    const [p, project, kind, id, queue] = parts;
    if (p !== "p" || !project) return HOME;
    if (!kind) {
      const module = new URLSearchParams(queryString).get("module") ?? undefined;
      return { route: "project", project, ...(module ? { module } : {}) };
    }
    if (kind === "settings") return { route: "settings", project };
    if (kind === "templates" && (id === "intent" || id === "journey") && queue) return { route: "template", project, kind: id, name: queue };
    if (kind === "templates") return { route: "templates", project };
    if (kind === "t" && id && queue === "journey") return { route: "journey", project, job: id };
    if (kind === "t" && id) return { route: "job", project, job: id, plan: queue === "plan" };
  } catch {
    // hash with invalid escape: treated as garbage
  }
  return HOME;
}
