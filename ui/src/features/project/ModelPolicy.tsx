import { errorText } from "../../lib/format";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { fetchProjectPolicy, postProjectPolicy, type Harness, type ModelPolicyBody, type Project } from "../../api";
import { useMessages } from "../../i18n";

const ROLES = ["review", "fix", "explore"] as const;
const list = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);

/// The `models` section of the project's policy, edited as a form. Saving rewrites that section only; the
/// server refuses what would not read back, and says why.
export function ModelPolicy({ project, editable }: { project: Project; editable: boolean }) {
  const m = useMessages().project;
  const queryClient = useQueryClient();
  const policy = useQuery({ queryKey: ["policy", project.id], queryFn: () => fetchProjectPolicy(project.id) });
  const p = policy.data;
  const [byDefault, setByDefault] = useState("");
  const [allowed, setAllowed] = useState("");
  const [confirm, setConfirm] = useState("");
  const [mixing, setMixing] = useState(false);
  const [roles, setRoles] = useState<Record<string, string>>({});
  const [state, setState] = useState<{ saving: boolean; saved: boolean; error: string | null }>({ saving: false, saved: false, error: null });

  useEffect(() => {
    if (!p) return;
    setByDefault(p.by_default ?? "");
    setAllowed(p.allowed.join(", "));
    setConfirm(p.require_confirmation.join(", "));
    setMixing(p.allow_mixing);
    setRoles(p.by_role);
  }, [p]);

  async function save() {
    setState({ saving: true, saved: false, error: null });
    try {
      const by_role: ModelPolicyBody["by_role"] = {};
      for (const r of ROLES) {
        const v = (roles[r] ?? "").trim();
        if (!v) continue;
        // `harness · model` or just `model`.
        const [a, b] = v.split("·").map((x) => x.trim());
        by_role[r] = b ? { harness: a as Harness, model: b } : { harness: null, model: a };
      }
      await postProjectPolicy(project.id, { by_default: byDefault.trim() || null, allowed: list(allowed), require_confirmation: list(confirm), allow_mixing: mixing, by_role });
      await queryClient.invalidateQueries({ queryKey: ["policy", project.id] });
      setState({ saving: false, saved: true, error: null });
    } catch (e) {
      setState({ saving: false, saved: false, error: errorText(e) });
    }
  }

  const field = (label: string, value: string, set: (v: string) => void, hint?: string) => (
    <label className="setting-row">
      <span>{label}{hint ? <small className="grey"> {hint}</small> : null}</span>
      <input value={value} onChange={(e) => set(e.target.value)} disabled={!editable || state.saving} />
    </label>
  );

  return (
    <section>
      <h2>{m.allowedModels}</h2>
      {p && !p.file ? <p className="grey">{m.policyDefault}</p> : null}
      {p?.error ? <p className="notice-line">{p.error}</p> : null}
      <p className="grey">{m.policyHint}</p>
      {field(m.byDefault, byDefault, setByDefault)}
      {field(m.allowed, allowed, setAllowed)}
      {field(m.askConfirmation, confirm, setConfirm)}
      <label className="setting-row">
        <span>{m.mixModels}</span>
        <input type="checkbox" checked={mixing} onChange={(e) => setMixing(e.target.checked)} disabled={!editable || state.saving} />
      </label>
      <h3>{m.byRole}</h3>
      <p className="grey">{m.policyRoleHint}</p>
      {ROLES.map((r) => field(m.roleNames[r] ?? r, roles[r] ?? "", (v) => setRoles((x) => ({ ...x, [r]: v }))))}
      {state.error ? <p className="notice-line">{state.error}</p> : null}
      {state.saved ? <p className="grey">{m.policySaved}</p> : null}
      {editable ? (
        <button type="button" className="button" disabled={state.saving} onClick={() => void save()}>
          {state.saving ? m.policySaving : m.policySave}
        </button>
      ) : (
        <p className="grey">{m.policyReadOnly}</p>
      )}
    </section>
  );
}
