import { useEffect, useState } from 'react';

export default function App() {
  const [status, setStatus] = useState(null);
  const [error, setError] = useState(null);

  useEffect(() => {
    let cancelled = false;

    fetch('/status')
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((data) => {
        if (!cancelled) setStatus(data);
      })
      .catch((err) => {
        if (!cancelled) setError(err.message);
      });

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="card">
      <h1>Server status</h1>
      {error && <p className="error">Failed to fetch /status: {error}</p>}
      {!error && status === null && <p className="muted">Loading…</p>}
      {status && (
        <pre className="status">{JSON.stringify(status, null, 2)}</pre>
      )}
    </main>
  );
}
