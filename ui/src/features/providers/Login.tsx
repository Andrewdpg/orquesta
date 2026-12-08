import { useState } from "react";
import { saveToken } from "../../api";
import { useMessages } from "../../i18n";

/// Remote mode: the page arrives without a token and asks for one before reading anything.
export function Login() {
  const m = useMessages().providers;
  const [token, setToken] = useState("");
  return (
    <div className="home">
      <div className="home-col">
        <h1>orquesta</h1>
        <p className="sub">
          {m.loginAsk} <code>~/.local/share/orquesta/api-token</code> {m.loginWhere}
        </p>
        <form
          className="box-fields"
          onSubmit={(e) => {
            e.preventDefault();
            saveToken(token.trim());
            window.location.reload();
          }}
        >
          <label>
            {m.token}
            <input type="password" value={token} onChange={(e) => setToken(e.target.value)} autoComplete="off" autoFocus />
          </label>
          <button type="submit" className="button primary" disabled={!token.trim()}>
            {m.enter}
          </button>
        </form>
      </div>
    </div>
  );
}
