// Preparation types imported from the generated Rust contract (orquesta-engine and orquesta-env).
import type {
  Baselines,
  BaselineCheck,
  State,
  Save,
  Piece,
  Proposal,
  Service,
  ServiceFile,
} from "../../api";

// We re-export the generated types, dropping the hand-written duplicate definitions
// and keeping the feature's compatibility aliases.
export type {
  Baselines,
  BaselineCheck,
  State,
  State as PreparationDetail,
  Save,
  Save as GuardarPreparacion,
  Piece,
  Proposal,
  Proposal as PreparationProposalData,
  Service,
  ServiceFile,
};
