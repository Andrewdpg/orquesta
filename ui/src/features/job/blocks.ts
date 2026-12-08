export type PlanBeingEdited = { unsaved: boolean; requiresModels: boolean; modelsOk: boolean };

/// Which buttons of the decision bar are locked. The plan conditions (unsaved changes,
/// unconfirmed models) only block "Approve plan". Reject only waits for the action in progress: the
/// engine does not require having seen the permissions in order to reject.
export function blocks(e: { busy: boolean; rejections: number; seen: boolean; originHalted?: boolean; plan?: PlanBeingEdited }): {
  approve: boolean;
  others: boolean;
  reject: boolean;
} {
  const others = e.busy || (e.rejections > 0 && !e.seen);
  const p = e.plan;
  return { others, reject: e.busy, approve: others || Boolean(e.originHalted) || Boolean(p && (p.unsaved || (p.requiresModels && !p.modelsOk))) };
}
