import { errorText } from "../../lib/format";
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  savePreparation,
  postArchivar,
} from "../../api";
import { msg } from "../../i18n/index.ts";
import type {
  Baselines,
  BaselineCheck,
  GuardarPreparacion,
  PreparationDetail as PreparationState,
  Service,
} from "./types";

export type Draft = { dockerfile: string; services: Service[]; baselines: Baselines };
export type Dirty = { dockerfile: boolean; services: boolean; baselines: boolean };
export type Checks = "environment" | "checks";

export const baselinesEmpty = (): Baselines => ({ environment: [], checks: [], guidelines: [], attempts: 3 });

export function draftOf(e: PreparationState): Draft {
  const services = e.proposal?.services.value ?? e.services.value ?? [];
  const baselines = e.proposal?.baselines.value ?? e.baselines.value ?? baselinesEmpty();
  const dockerfile = (e.proposal?.dockerfile ?? e.dockerfile ?? "").replace(/\n$/, "");
  return { dockerfile, services, baselines };
}

export function newService(services: Service[]): Service {
  let n = services.length + 1;
  while (services.some((s) => s.name === `service-${n}`)) n += 1;
  return { name: `service-${n}`, image: "", command: null, port: 8000, environment: [], files: [], restore: null };
}

export type PreparationDraft = ReturnType<typeof usePreparationDraft>;

export function usePreparationDraft({
  projectId,
  rawData,
  readOnly,
  refetch,
}: {
  projectId: string;
  rawData: PreparationState | undefined;
  readOnly: boolean;
  refetch: () => Promise<unknown>;
}) {
  const queryClient = useQueryClient();
  const [draftValue, setDraft] = useState<Draft>({ dockerfile: "", services: [], baselines: baselinesEmpty() });
  const [dirty, setDirty] = useState<Dirty>({ dockerfile: false, services: false, baselines: false });
  const [rewrite, setRewrite] = useState<{ services: boolean; baselines: boolean }>({ services: false, baselines: false });
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const loaded = useRef<PreparationState | null>(null);

  const proposal = rawData?.proposal ?? null;

  useEffect(() => {
    if (!rawData) return;
    const previous = loaded.current;
    const first = previous === null;
    const otherProposal = (previous?.proposal?.job ?? null) !== (rawData.proposal?.job ?? null);
    loaded.current = rawData;
    if (first || otherProposal) {
      setDraft(draftOf(rawData));
      setDirty({ dockerfile: false, services: false, baselines: false });
      setRewrite({ services: false, baselines: false });
      setError(null);
      return;
    }
    const next = draftOf(rawData);
    setDraft((b) => ({
      dockerfile: dirty.dockerfile ? b.dockerfile : next.dockerfile,
      services: dirty.services ? b.services : next.services,
      baselines: dirty.baselines ? b.baselines : next.baselines,
    }));
  }, [rawData, dirty]);

  function changeDockerfile(text: string) {
    setDraft((b) => ({ ...b, dockerfile: text }));
    setDirty((s) => ({ ...s, dockerfile: true }));
  }

  function changeService(i: number, patch: Partial<Service>) {
    setDraft((b) => ({ ...b, services: b.services.map((s, j) => (j === i ? { ...s, ...patch } : s)) }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function addService() {
    setDraft((b) => ({ ...b, services: [...b.services, newService(b.services)] }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function removeService(i: number) {
    setDraft((b) => ({ ...b, services: b.services.filter((_, j) => j !== i) }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function changeFile(i: number, j: number, patch: Partial<Service["files"][number]>) {
    setDraft((b) => ({
      ...b,
      services: b.services.map((s, k) =>
        k === i ? { ...s, files: s.files.map((a, l) => (l === j ? { ...a, ...patch } : a)) } : s,
      ),
    }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function addFile(i: number) {
    setDraft((b) => ({
      ...b,
      services: b.services.map((s, k) => (k === i ? { ...s, files: [...s.files, { from: "", to: "" }] } : s)),
    }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function removeFile(i: number, j: number) {
    setDraft((b) => ({
      ...b,
      services: b.services.map((s, k) => (k === i ? { ...s, files: s.files.filter((_, l) => l !== j) } : s)),
    }));
    setDirty((s) => ({ ...s, services: true }));
  }

  function changeBaselines(patch: Partial<Baselines>) {
    setDraft((b) => ({ ...b, baselines: { ...b.baselines, ...patch } }));
    setDirty((s) => ({ ...s, baselines: true }));
  }

  function changeCheck(kind: Checks, i: number, patch: Partial<BaselineCheck>) {
    setDraft((b) => ({
      ...b,
      baselines: { ...b.baselines, [kind]: b.baselines[kind].map((c, j) => (j === i ? { ...c, ...patch } : c)) },
    }));
    setDirty((s) => ({ ...s, baselines: true }));
  }

  function addCheck(kind: Checks) {
    setDraft((b) => ({
      ...b,
      baselines: { ...b.baselines, [kind]: [...b.baselines[kind], { name: "", command: "" }] },
    }));
    setDirty((s) => ({ ...s, baselines: true }));
  }

  function removeCheck(kind: Checks, i: number) {
    setDraft((b) => ({
      ...b,
      baselines: { ...b.baselines, [kind]: b.baselines[kind].filter((_, j) => j !== i) },
    }));
    setDirty((s) => ({ ...s, baselines: true }));
  }

  function rewritePiece(que: "services" | "baselines") {
    setRewrite((r) => ({ ...r, [que]: true }));
    if (que === "services") {
      setDraft((b) => ({ ...b, services: [] }));
      setDirty((s) => ({ ...s, services: true }));
    } else {
      setDraft((b) => ({ ...b, baselines: baselinesEmpty() }));
      setDirty((s) => ({ ...s, baselines: true }));
    }
  }

  async function save() {
    const m = msg().preparation;
    if (saving || readOnly) return;
    const includeDockerfile = dirty.dockerfile || proposal?.dockerfile != null;
    const includeServices = dirty.services || proposal?.services.value != null;
    const includeBaselines = dirty.baselines || proposal?.baselines.value != null;
    const payload: GuardarPreparacion = {};
    if (includeDockerfile) payload.dockerfile = draftValue.dockerfile;
    if (includeServices) payload.services = draftValue.services;
    if (includeBaselines) payload.baselines = draftValue.baselines;
    if (proposal) payload.proposal = proposal.job;
    if (!includeDockerfile && !includeServices && !includeBaselines && !proposal) {
      setNotice(m.noChanges);
      return;
    }
    if (
      proposal &&
      (proposal.errors.length || proposal.services.error || proposal.baselines.error) &&
      !includeDockerfile &&
      !includeServices &&
      !includeBaselines
    ) {
      setError(m.invalidProposal);
      return;
    }
    const lost: string[] = [];
    if (includeServices && (rawData?.services.comments || proposal?.services.comments)) lost.push("services.yaml");
    if (includeBaselines && (rawData?.baselines.comments || proposal?.baselines.comments)) lost.push("baselines.yaml");
    if (lost.length && !window.confirm(m.losesComments(lost.join(m.andSeparator)))) return;
    // A service file taken from inside the project would sit where the agent writes: it is copied
    // outside, and only if the person agrees.
    const inside = includeServices
      ? draftValue.services.flatMap((s) => s.files.filter((f) => !f.from.startsWith("/")).map((f) => f.from))
      : [];
    if (inside.length) {
      if (!window.confirm(m.copiesFiles(inside.join(", ")))) return;
      payload.copy_files = true;
    }
    // Pieces of the proposal that are not saved (invalid ones) are lost when it is archived: say which.
    const dropped: string[] = [];
    if (proposal && !includeServices && proposal.services.text != null) dropped.push("services.yaml");
    if (proposal && !includeBaselines && proposal.baselines.text != null) dropped.push("baselines.yaml");
    if (dropped.length) {
      if (!window.confirm(m.losesPieces(dropped.join(m.andSeparator)))) return;
      payload.discard = true;
    }
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await savePreparation(projectId, payload);
      setDirty({ dockerfile: false, services: false, baselines: false });
      await refetch();
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      setNotice(m.saved);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setSaving(false);
    }
  }

  async function discard() {
    const m = msg().preparation;
    if (!proposal) return;
    if (!window.confirm(m.confirmDiscard(proposal.job))) return;
    setSaving(true);
    setError(null);
    try {
      await postArchivar(projectId, proposal.job);
      setDirty({ dockerfile: false, services: false, baselines: false });
      await refetch();
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      setNotice(m.discarded);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setSaving(false);
    }
  }

  return {
    draftValue,
    dirty,
    rewrite,
    error,
    setError,
    notice,
    setNotice,
    saving,
    changeDockerfile,
    changeService,
    addService,
    removeService,
    changeFile,
    addFile,
    removeFile,
    changeBaselines,
    changeCheck,
    addCheck,
    removeCheck,
    rewritePiece,
    save,
    discard,
  };
}
