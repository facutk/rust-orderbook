import { useEffect } from 'react';

const VERSION_CHECK_INTERVAL_MS = 30_000;
export const BACKEND_RECONNECTED_EVENT = 'app:backend-reconnected';

async function fetchGitSha() {
  const controller = new AbortController();
  const timeoutId = window.setTimeout(() => controller.abort(), 5000);

  try {
    const response = await fetch(`/status?ts=${Date.now()}`, {
      cache: 'no-store',
      signal: controller.signal,
    });
    if (!response.ok) return null;

    const body = await response.json();
    return typeof body?.git_sha === 'string' && body.git_sha.trim()
      ? body.git_sha
      : null;
  } finally {
    window.clearTimeout(timeoutId);
  }
}

export default function useVersionCheck() {
  useEffect(() => {
    let disposed = false;
    let checking = false;
    let knownSha = null;

    async function checkForNewVersion() {
      if (disposed || checking) return;
      checking = true;

      try {
        const nextSha = await fetchGitSha();
        if (disposed || !nextSha) return;

        if (!knownSha) {
          knownSha = nextSha;
          return;
        }

        if (knownSha !== nextSha) {
          window.location.reload();
        }
      } catch {
        // Ignore transient network errors while resuming.
      } finally {
        checking = false;
      }
    }

    function handleVisibilityChange() {
      if (document.visibilityState === 'visible') {
        checkForNewVersion();
      }
    }

    function handlePageShow(event) {
      if (event.persisted) {
        checkForNewVersion();
      }
    }

    function handleReconnect() {
      checkForNewVersion();
    }

    function pollWhileVisible() {
      if (document.visibilityState === 'visible') {
        checkForNewVersion();
      }
    }

    checkForNewVersion();
    const intervalId = window.setInterval(
      pollWhileVisible,
      VERSION_CHECK_INTERVAL_MS,
    );
    document.addEventListener('visibilitychange', handleVisibilityChange);
    window.addEventListener('focus', checkForNewVersion);
    window.addEventListener('online', checkForNewVersion);
    window.addEventListener('pageshow', handlePageShow);
    window.addEventListener(BACKEND_RECONNECTED_EVENT, handleReconnect);

    return () => {
      disposed = true;
      window.clearInterval(intervalId);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      window.removeEventListener('focus', checkForNewVersion);
      window.removeEventListener('online', checkForNewVersion);
      window.removeEventListener('pageshow', handlePageShow);
      window.removeEventListener(BACKEND_RECONNECTED_EVENT, handleReconnect);
    };
  }, []);
}
