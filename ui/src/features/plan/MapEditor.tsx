import { errorText } from "../../lib/format";
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { postMap, type AreaFindings, type Map } from "../../api";
import { useMessages } from "../../i18n";
import { ModelSelect } from "../../ui/ModelSelect";
import { AreaFindingsList } from "./AreaFindingsList";
import { findingsOf } from "./findings";
import { addArea, agentSummary, atOnce, areaSlug, mergeAreas, origins, removeAreas, setAgent, splitArea, updateArea } from "./mapEdit";

/// The research map while it waits for approval: each area with where it came from and who will research
/// it, which can be removed, merged, added or given another agent one by one, for several, or for all.
/// Every change is saved at once (the server checks it with the rules of the approval), so there is
/// nothing to save apart from approving.
export function MapEditor({
  projectId,
  job,
  map,
  defaultAgent,
  confirm,
  digest,
  afterApproval,
  researched,
  findings,
  parallel,
}: {
  projectId: string;
  job: string;
  map: Map;
  /** What an area without an agent of its own runs with: the research step's. */
  defaultAgent: string;
  /** The areas whose agent the policy asks the person to confirm. */
  confirm: string[];
  /** The fingerprint of the map as the page read it: an edit over a newer one is refused. */
  digest: string;
  /** The map is already approved: the agent of what has not run can still change. */
  afterApproval: boolean;
  /** Areas that were already researched: changing their agent would change nothing. */
  researched: string[];
  /** What each researched area found. */
  findings: AreaFindings[];
  /** How many agents a fan-out runs at once; null if it could not be read. */
  parallel: number | null;
}) {
  const m = useMessages().plan;
  const t = m.mapEditor;
  const queryClient = useQueryClient();
  const [selected, setSelected] = useState<string[]>([]);
  const [picked, setPicked] = useState<string | null>(null);
  const [filter, setFilter] = useState<string | null>(null);
  const [bulk, setBulk] = useState("");
  const [all, setAll] = useState("");
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState({ name: "", why: "", question: "" });
  const [newQuestion, setNewQuestion] = useState("");
  const [splitting, setSplitting] = useState<{ name: string; moved: number[] } | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /// An approved map gives areas a model the policy asks to confirm: what was tried waits for a yes.
  const [asking, setAsking] = useState<{ map: Map; areas: string[] } | null>(null);

  const save = async (next: Map | null, confirmed = false): Promise<boolean> => {
    if (!next || next === map) return false;
    setSaving(true);
    setError(null);
    setAsking(null);
    try {
      const answer = await postMap(projectId, job, next, digest, confirmed);
      if (!answer.saved) {
        setAsking({ map: next, areas: answer.confirm });
        return false;
      }
      await queryClient.invalidateQueries({ queryKey: ["job"] });
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setSaving(false);
    }
  };

  const names = map.areas.map((a) => a.name);
  const kept = selected.filter((n) => names.includes(n));
  /// The areas whose agent can change: the ones to research that have not run yet.
  const changeable = (xs: string[]) => xs.filter((n) => !researched.includes(n) && map.areas.find((a) => a.name === n)?.decision === "research");
  const shown = map.areas.filter((a) => !filter || (a.from ?? []).includes(filter));
  // The area on the right is always one: the one picked, or else the first.
  const active = map.areas.some((a) => a.name === picked) ? picked : (map.areas[0]?.name ?? null);
  const detail = map.areas.find((a) => a.name === active) ?? null;
  const toggle = (name: string) => setSelected(kept.includes(name) ? kept.filter((n) => n !== name) : [...kept, name]);
  const agentOf = (a: Map["areas"][number]) => a.agent?.model ?? defaultAgent;
  const addNew = async () => {
    const next = addArea(map, areaSlug(draft.name), draft.why, draft.question);
    if (!next) return setError(t.invalidNew);
    if (await save(next)) {
      setAdding(false);
      setDraft({ name: "", why: "", question: "" });
    }
  };

  return (
    <div className="map-editor" aria-busy={saving}>
      <div className="map-cols">
      <div className="map-left">
      <div className="k sec-head">{m.areas(map.areas.length)}{origins(map).length ? ` · ${t.fromProposals(origins(map).length)}` : ""}{saving ? ` · ${t.saving}` : ""}</div>
      {error ? <p className="notice-line" role="alert">{error}</p> : null}
      {afterApproval ? <p className="grey">{t.afterApproval}</p> : null}
      {asking ? (
        <p className="notice-line" role="alert">
          {t.needsConfirm(asking.areas.join(", "))}{" "}
          <button type="button" className="link" disabled={saving} onClick={() => void save(asking.map, true)}>{t.confirmApply}</button>
        </p>
      ) : null}

      <div className="map-tools">
        {origins(map).length ? (
          <span className="map-filter">
            {t.filter}{" "}
            {[null, ...origins(map)].map((o) => (
              <button key={o ?? "all"} type="button" className={`chip${filter === o ? " on" : ""}`} onClick={() => setFilter(o)}>{o ?? t.everything}</button>
            ))}
          </span>
        ) : null}
        <button type="button" className="button" disabled={kept.length < 2 || saving || kept.some((n) => researched.includes(n))} onClick={() => void save(mergeAreas(map, kept)).then(() => setSelected([]))}>{t.merge(kept.length)}</button>
        <button type="button" className="button" onClick={() => setAdding(!adding)}>{t.add}</button>
      </div>

      {adding ? (
        <div className="map-add">
          <input value={draft.name} placeholder={t.newName} aria-label={t.newName} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          <input value={draft.why} placeholder={t.newWhy} aria-label={t.newWhy} onChange={(e) => setDraft({ ...draft, why: e.target.value })} />
          <input value={draft.question} placeholder={t.newQuestion} aria-label={t.newQuestion} onChange={(e) => setDraft({ ...draft, question: e.target.value })} />
          <button type="button" className="button" disabled={saving} onClick={() => void addNew()}>{t.addConfirm}</button>
          <button type="button" className="link" onClick={() => setAdding(false)}>{t.cancel}</button>
        </div>
      ) : null}

      <div className="map-bulk">
        <label>
          <input type="checkbox" checked={kept.length === names.length} onChange={(e) => setSelected(e.target.checked ? names : [])} /> {t.all}
        </label>
        {kept.length ? (
          <>
            <b>{t.selected(kept.length)}</b>
            <ModelSelect value={bulk} onChange={setBulk} ariaLabel={t.agentLabel} />
            <button type="button" className="button" disabled={!bulk || saving || !changeable(kept).length} onClick={() => void save(setAgent(map, changeable(kept), { model: bulk }))}>{t.applyTo(changeable(kept).length)}</button>
            <button type="button" className="link" disabled={saving} onClick={() => void save(setAgent(map, changeable(kept), null))}>{t.backToDefault}</button>
          </>
        ) : null}
      </div>

      {shown.map((a) => (
        <div key={a.name} className={`map-area map-row${active === a.name ? " on" : ""}`}>
          <label className="map-pick">
            <input type="checkbox" checked={kept.includes(a.name)} onChange={() => toggle(a.name)} aria-label={a.name} />
          </label>
          <button type="button" className="map-open" aria-current={active === a.name} onClick={() => setPicked(a.name)}>
            <b>{a.name}</b>{a.decision !== "research" ? <> <small>{(m.decision as Record<string, string>)[a.decision === "not_applicable" ? "notApplicable" : a.decision]}</small></> : null}
          </button>
          {(a.from ?? []).length ? <small className="map-from">{(a.from ?? []).join(" · ")}</small> : null}
          {a.decision === "research" ? <small className={a.agent ? "map-chip own" : "map-chip"} title={agentOf(a)}>{agentOf(a).split(" · ").at(-1)}</small> : null}
          {researched.includes(a.name) ? <small className="grey">{t.researched}</small> : null}
          {confirm.includes(a.name) ? <small className="broken-text">{t.confirm}</small> : null}
          {findingsOf(findings, a.name).length ? <small>{t.findings(findingsOf(findings, a.name).length)}</small> : null}
          <AreaFindingsList findings={findingsOf(findings, a.name)} />
        </div>
      ))}

      </div>
      <div className="map-right">
      {detail ? (
        <div className="map-detail" key={`${detail.name}-${JSON.stringify(detail)}`}>
          <div><div className="k">{t.selectedArea}</div><h4 className="map-name">{detail.name}</h4></div>
          <label className="map-field">
            <span>{t.why}</span>
            <textarea defaultValue={detail.why} rows={2} onBlur={(e) => void save(e.target.value === detail.why ? map : updateArea(map, detail.name, { why: e.target.value }))} />
            {(detail.from ?? []).length ? <span className="map-origins">{(detail.from ?? []).map((o) => <small key={o} className="map-chip">{t.from(o)}</small>)}</span> : null}
          </label>
          <div className="map-field">
            <span>{t.questions}</span>
            {detail.questions.map((q, i) => (
              <input
                key={`${i}-${q}`}
                defaultValue={q}
                aria-label={`${t.questions} ${i + 1}`}
                onBlur={(e) => {
                  const next = detail.questions.flatMap((x, j) => (j !== i ? [x] : e.target.value.trim() ? [e.target.value.trim()] : []));
                  void save(JSON.stringify(next) === JSON.stringify(detail.questions) ? map : updateArea(map, detail.name, { questions: next }));
                }}
              />
            ))}
            <span className="map-newq">
              <input value={newQuestion} placeholder={t.noQuestion} aria-label={t.addQuestion} onChange={(e) => setNewQuestion(e.target.value)} />
              <button type="button" className="link" disabled={!newQuestion.trim() || saving} onClick={() => void save(updateArea(map, detail.name, { questions: [...detail.questions, newQuestion.trim()] })).then(() => setNewQuestion(""))}>{t.addQuestion}</button>
            </span>
          </div>
          {detail.decision === "research" ? (
            <div className="map-field">
              <span>{t.agentOf(detail.name)}</span>
              <ModelSelect value={detail.agent?.model ?? ""} onChange={(model) => void save(setAgent(map, [detail.name], { model }))} ariaLabel={t.agentOf(detail.name)} disabled={researched.includes(detail.name)} />
              <small className="grey">
                {detail.agent ? t.differs(defaultAgent) : t.defaultIs(defaultAgent)}{" "}
                {researched.includes(detail.name) ? t.researchedNote : null}
                {detail.agent && !researched.includes(detail.name) ? <button type="button" className="link" onClick={() => void save(setAgent(map, [detail.name], null))}>{t.backToDefault}</button> : null}
              </small>
            </div>
          ) : null}
          {detail.decision === "research" && !researched.includes(detail.name) && detail.questions.length > 1 ? (
            <div className="map-field">
              <button type="button" className="link" onClick={() => setSplitting(splitting ? null : { name: "", moved: [] })}>{t.split}</button>
              {splitting ? (
                <div className="map-split">
                  <input value={splitting.name} placeholder={t.splitName} aria-label={t.splitName} onChange={(e) => setSplitting({ ...splitting, name: areaSlug(e.target.value) })} />
                  <span>{t.splitMove}</span>
                  {detail.questions.map((q, i) => (
                    <label key={`${i}-${q}`} className="review-check">
                      <input type="checkbox" checked={splitting.moved.includes(i)} onChange={(e) => setSplitting({ ...splitting, moved: e.target.checked ? [...splitting.moved, i] : splitting.moved.filter((x) => x !== i) })} /> {q}
                    </label>
                  ))}
                  <button
                    type="button"
                    className="button"
                    disabled={saving}
                    onClick={async () => {
                      const next = splitArea(map, detail.name, splitting.name, splitting.moved);
                      if (!next) return setError(t.splitInvalid);
                      if (await save(next)) setSplitting(null);
                    }}
                  >
                    {t.splitConfirm}
                  </button>
                </div>
              ) : null}
            </div>
          ) : null}
          <button type="button" className="button broken map-remove" disabled={saving || map.areas.length < 2 || researched.includes(detail.name)} onClick={() => void save(removeAreas(map, [detail.name])).then(() => setPicked(null))}>{t.remove}</button>
        </div>
      ) : null}

      </div>
      </div>

      <div className="map-foot">
      <p className="map-summary" role="status">
        <b>{t.summaryAreas(agentSummary(map, defaultAgent).reduce((n, [, c]) => n + c, 0))}</b>{" "}
        <span className="grey">
          {t.summaryModels(agentSummary(map, defaultAgent).map(([who, c]) => `${who} ×${c}`).join(", "))}{" "}
          {atOnce(map, parallel) ? <>{t.summaryParallel(atOnce(map, parallel) ?? 0)}{" "}</> : null}
          {confirm.length ? t.summaryConfirm(confirm.length) : t.summaryNoConfirm}
        </span>
      </p>

      <div className="map-all">
        <span>{t.applyAll(changeable(names).length)}</span>
        <ModelSelect value={all} onChange={setAll} ariaLabel={t.agentLabel} />
        <button type="button" className="button" disabled={!all || saving || !changeable(names).length} onClick={() => void save(setAgent(map, changeable(names), { model: all }))}>{t.applyTo(changeable(names).length)}</button>
      </div>
      </div>
    </div>
  );
}
