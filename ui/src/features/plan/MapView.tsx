import type { AreaFindings, Map } from "../../api";
import { AreaFindingsList } from "./AreaFindingsList";
import { findingsOf } from "./findings";
import { Markdown } from "../../ui/Markdown";
import { useMessages } from "../../i18n";

/// The decision values that arrive from the backend, with the catalog key that names them.
const DECISION_KEY: Record<string, "research" | "notApplicable" | "verified"> = {
  research: "research",
  not_applicable: "notApplicable",
  verified: "verified",
};

/// The structured map the backend already read; there is no need to open the YAML to understand it.
export function MapView({ map, findings = [] }: { map: Map; findings?: AreaFindings[] }) {
  const m = useMessages().plan;
  return (
    <div>
      <div className="k sec-head">{m.researchMap} · {m.areas(map.areas.length)}</div>
      {map.areas.map((a) => {
        const key = DECISION_KEY[a.decision];
        return (
          <div key={a.name} className="map-area">
            <b>{a.name}</b> <small>{key ? m.decision[key] : a.decision}</small>
            {(a.from ?? []).length ? <small> · {m.mapEditor.from((a.from ?? []).join(", "))}</small> : null}
            {a.agent ? <small className="step-agent own"> · {a.agent.model}</small> : null}
            {findingsOf(findings, a.name).length ? <small> · {m.mapEditor.findings(findingsOf(findings, a.name).length)}</small> : null}
            {a.why ? <Markdown text={a.why} /> : null}
            {a.questions.length ? <ul className="questions">{a.questions.map((q, i) => <li key={i}>{q}</li>)}</ul> : null}
            <AreaFindingsList findings={findingsOf(findings, a.name)} />
          </div>
        );
      })}
    </div>
  );
}
