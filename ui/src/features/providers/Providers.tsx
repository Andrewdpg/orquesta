import { errorText } from "../../lib/format";
import { Hint } from "../../ui/Hint";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  connectProvider,
  disconnectProvider,
  sendCode,
  fetchProviders,
  testProvider,
  type Provider,
} from "../../api";
import { ErrorPanel, Orbit } from "../../ui/common";
import { DockerCard } from "./DockerCard";
import { useMessages } from "../../i18n";

export const NAMES: Record<string, string> = { claude: "Claude", opencode: "OpenCode", agy: "Antigravity" };

const inProgress = (p: Provider) => p.connection?.state === "starting" || p.connection?.state === "waiting";

export function Providers({ readOnly }: { readOnly: boolean }) {
  const m = useMessages().providers;
  const qc = useQueryClient();
  const { data, error, isPending, refetch } = useQuery({
    queryKey: ["providers"],
    queryFn: fetchProviders,
    // While a login is open it is checked often: the code arrives from another tab.
    refetchInterval: (q) => (q.state.data?.some(inProgress) ? 2000 : false),
  });
  const invalidateProviders = () => void qc.invalidateQueries({ queryKey: ["providers"] });

  return (
    <div className="home releases providers">
      <div className="home-col">
        <h1>{m.title}</h1>
        <p className="sub">{m.intro}</p>
        <DockerCard readOnly={readOnly} />
        {isPending ? (
          <div className="loading"><Orbit /><b>{m.reading}</b></div>
        ) : error ? (
          <ErrorPanel error={errorText(error)} onRetry={() => void refetch()} />
        ) : (
          <div className="providers-grid">
            {data?.map((p) => <Row key={p.harness} p={p} readOnly={readOnly} onChanged={invalidateProviders} />)}
          </div>
        )}
      </div>
    </div>
  );
}

function Row({ p, readOnly, onChanged }: { p: Provider; readOnly: boolean; onChanged: () => void }) {
  const m = useMessages().providers;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [code, setCode] = useState("");
  // Between sending the code and the login ending there is a wait with nothing else to show.
  const [verifying, setVerifying] = useState(false);
  const [itemKey, setKey] = useState("");
  const [provider, setProvider] = useState(p.providers[0] ?? "");

  const loginOpen = p.connection?.state === "starting" || p.connection?.state === "waiting";
  // A login that ended (connected or failed) frees the next attempt.
  useEffect(() => { if (!loginOpen) setVerifying(false); }, [loginOpen]);

  const runAction = async (f: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await f();
      if (ok) setNotice(ok);
      onChanged();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const c = p.connection;
  const state = p.error
    ? m.stateError(p.error)
    : p.connected
      ? m.connected(p.origin ?? m.storeOrigin)
      : m.notConnected;

  return (
    <section className={`provider-card${c?.state === "waiting" ? " waiting" : ""}`}>
      <div className="provider-head">
        <h2>{NAMES[p.harness] ?? p.harness}</h2>
        <span className={`provider-pill${p.connected && !p.error ? " ok" : ""}`}>{p.connected && !p.error ? m.statusConnected : m.statusNotConnected}</span>
      </div>
      <p className="sub">{state}</p>

      {c?.state === "starting" ? <p className="sub" role="status">{verifying ? m.verifyingCode : m.opening}</p> : null}
      {c?.state === "waiting" && !readOnly ? (
        <div className="box-fields">
          <a className="button" href={c.link} target="_blank" rel="noreferrer noopener">
            {m.openLogin}
          </a>
          <label>
            {m.code}
            <input value={code} onChange={(e) => setCode(e.target.value)} autoComplete="off" disabled={busy || verifying} />
          </label>
          <button
            type="button"
            className="button primary"
            disabled={busy || verifying || !code.trim()}
            onClick={() => void runAction(async () => { await sendCode(p.harness, code.trim()); setCode(""); setVerifying(true); })}
          >
            {m.submitCode}
          </button>
          {verifying ? <p className="sub" role="status">{m.verifyingCode}</p> : null}
          {p.harness === "agy" ? <p className="sub">{m.agyWaits(60)}</p> : null}
        </div>
      ) : null}
      {c?.state === "failure" ? <p className="box-error">{c.reason}</p> : null}

      {readOnly ? null : (
        <div className="box-fields">
          {p.shape === "api_key" ? (
            <>
              <label>
                {m.provider}
                <select value={provider} onChange={(e) => setProvider(e.target.value)} disabled={busy}>
                  {p.providers.map((x) => (
                    <option key={x} value={x}>{x}</option>
                  ))}
                </select>
              </label>
              <label>
                {m.apiKey}
                <input type="password" value={itemKey} onChange={(e) => setKey(e.target.value)} autoComplete="off" disabled={busy} />
              </label>
              <button
                type="button"
                className="button primary"
                disabled={busy || !itemKey.trim()}
                onClick={() =>
                  void runAction(async () => {
                    await connectProvider(p.harness, { provider, key: itemKey.trim() });
                    setKey("");
                  }, m.saved)
                }
              >
                {m.save}
              </button>
            </>
          ) : (
            <button type="button" className="button primary" disabled={busy || inProgress(p)} onClick={() => void runAction(() => connectProvider(p.harness))}>
              {p.connected ? m.reconnect : m.connect}
            </button>
          )}
          <button
            type="button"
            className="button"
            disabled={busy || !p.connected}
            onClick={() =>
              void runAction(async () => {
                const r = await testProvider(p.harness);
                if (!r.ok) throw new Error(r.reason ?? m.testFailed);
              }, m.responds)
            }
          >
            {m.test}
          </button>
          <Hint text={m.testHint} />
          <button
            type="button"
            className="button broken"
            disabled={busy || !p.connected}
            onClick={() => {
              if (window.confirm(m.confirmDisconnect(NAMES[p.harness] ?? p.harness))) {
                void runAction(() => disconnectProvider(p.harness));
              }
            }}
          >
            {m.disconnect}
          </button>
          <Hint text={m.disconnectHint} />
        </div>
      )}
      {notice ? <p className="sub">{notice}</p> : null}
      {error ? <p className="box-error">{error}</p> : null}
    </section>
  );
}
