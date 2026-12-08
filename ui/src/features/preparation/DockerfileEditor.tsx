import { lineDifference } from "./preparation";
import { useMessages } from "../../i18n";

export function DockerfileEditor({
  dockerfile,
  isDeclared,
  proposed,
  ready,
  hasProposal,
  isBlocked,
  onChange,
}: {
  dockerfile: string;
  isDeclared: string | null | undefined;
  proposed: string | null | undefined;
  ready: boolean;
  hasProposal: boolean;
  isBlocked: boolean;
  onChange: (text: string) => void;
}) {
  const m = useMessages().preparation;
  return (
    <div className="preparation-piece">
      <label className="field">
        <span>Dockerfile</span>
        <textarea
          className="preparation-text"
          value={dockerfile}
          onChange={(e) => onChange(e.target.value)}
          placeholder={m.dockerfilePlaceholder}
          disabled={isBlocked}
          aria-label="Dockerfile"
        />
        <small>{m.dockerfileHint}</small>
      </label>
      {ready && hasProposal ? (
        <div className="preparation-diff">
          <span className="note">{m.differenceFromDeclared}</span>
          {proposed == null ? (
            <p className="note">{m.proposalMissingDockerfile}</p>
          ) : lineDifference(isDeclared, proposed).length ? (
            <pre>{lineDifference(isDeclared, proposed).join("\n")}</pre>
          ) : (
            <p className="note">{m.noChange}</p>
          )}
        </div>
      ) : null}
    </div>
  );
}
