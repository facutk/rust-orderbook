import { useEffect, useRef, useState } from 'react';
import {
  HashRouter,
  Link,
  Navigate,
  NavLink,
  Route,
  Routes,
  useLocation,
  useNavigate,
  useSearchParams,
} from 'react-router';
import useVersionCheck from './hooks/useVersionCheck';
import { fetchGoogleEmail, loadGoogleIdentity } from './lib/googleAuth';
import { generateRandomEmail } from './lib/identity';
import ChatPage from './pages/ChatPage';
import FundingPage from './pages/FundingPage';
import OrderbookPage from './pages/OrderbookPage';

const GOOGLE_CLIENT_ID = (import.meta.env.VITE_GOOGLE_CLIENT_ID ?? '').trim();

function navClass({ isActive }) {
  return isActive ? 'nav-link active' : 'nav-link';
}

function AppLayout() {
  const location = useLocation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const [email, setEmail] = useState(
    () => searchParams.get('email') || generateRandomEmail(),
  );
  const [googleMessage, setGoogleMessage] = useState(null);
  const initialEmailRef = useRef(email);
  const previousSearchRef = useRef(location.search);
  const googleMessageTimerRef = useRef(null);
  const googleTokenClientRef = useRef(null);
  const googleAuthPendingRef = useRef(false);
  const showGoogleButton = !/@gmail\.com$/i.test(email.trim());

  useEffect(() => {
    return () => window.clearTimeout(googleMessageTimerRef.current);
  }, []);

  useEffect(() => {
    if (!GOOGLE_CLIENT_ID) return undefined;

    let cancelled = false;

    loadGoogleIdentity()
      .then((google) => {
        if (cancelled) return;

        googleTokenClientRef.current = google.accounts.oauth2.initTokenClient({
          client_id: GOOGLE_CLIENT_ID,
          scope: 'openid email profile',
          prompt: 'select_account',
          callback: (response) => {
            if (cancelled) return;
            googleAuthPendingRef.current = false;
            handleGoogleTokenResponse(response);
          },
          error_callback: () => {
            if (cancelled) return;
            googleAuthPendingRef.current = false;
            showGoogleMessage('Google sign-in was cancelled', 4000);
          },
        });
      })
      .catch(() => {
        if (!cancelled) {
          showGoogleMessage('Google sign-in failed to load', 4000);
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  function emailSearch(value) {
    const next = new URLSearchParams(searchParams);
    if (value) {
      next.set('email', value);
    } else {
      next.delete('email');
    }

    // URLSearchParams encodes "@" as "%40", but "@" is valid in a query
    // string. Keep email addresses readable while still encoding characters
    // such as "+" and spaces.
    const search = next.toString().replaceAll('%40', '@');
    return search ? `?${search}` : '';
  }

  function setEmailParam(value) {
    navigate(
      { pathname: location.pathname, search: emailSearch(value) },
      { replace: true },
    );
  }

  // On a fresh load with no email in the URL, persist the generated one.
  useEffect(() => {
    if ((searchParams.get('email') ?? '') !== initialEmailRef.current) {
      setEmailParam(initialEmailRef.current);
    }
    // Only intended for initial mount.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Keep the input in sync when the hash query changes externally (address
  // bar edits, pasted links, or fragment navigation).
  useEffect(() => {
    if (previousSearchRef.current === location.search) return;
    previousSearchRef.current = location.search;
    setEmail(searchParams.get('email') ?? '');
  }, [location.search, searchParams]);

  function handleEmailChange(value) {
    setEmail(value);
    setEmailParam(value);
  }

  function replaceEmailAndReload(nextEmail) {
    const nextUrl = new URL(window.location.href);
    const hash = window.location.hash || '#/';
    const queryIndex = hash.indexOf('?');
    const hashPath = queryIndex >= 0 ? hash.slice(0, queryIndex) : hash;
    const hashSearch = queryIndex >= 0 ? hash.slice(queryIndex + 1) : '';
    const params = new URLSearchParams(hashSearch);

    if (nextEmail) {
      params.set('email', nextEmail);
    } else {
      params.delete('email');
    }

    const search = params.toString().replaceAll('%40', '@');
    nextUrl.hash = `${hashPath}${search ? `?${search}` : ''}`;
    window.history.replaceState(window.history.state, '', nextUrl);
    window.location.reload();
  }

  function handleShuffleEmail() {
    replaceEmailAndReload(generateRandomEmail());
  }

  function showGoogleMessage(text, duration = 2500) {
    window.clearTimeout(googleMessageTimerRef.current);
    setGoogleMessage(text);
    if (duration <= 0) return;

    googleMessageTimerRef.current = window.setTimeout(() => {
      setGoogleMessage(null);
      googleMessageTimerRef.current = null;
    }, duration);
  }

  async function handleGoogleTokenResponse(response) {
    if (response?.error || !response?.access_token) {
      showGoogleMessage('Google sign-in was cancelled', 4000);
      return;
    }

    try {
      const nextEmail = await fetchGoogleEmail(response.access_token);
      replaceEmailAndReload(nextEmail);
    } catch {
      showGoogleMessage('Google sign-in failed', 4000);
    }
  }

  function handleGoogleSignIn() {
    if (!GOOGLE_CLIENT_ID) {
      showGoogleMessage('Google sign-in not configured yet');
      return;
    }

    const tokenClient = googleTokenClientRef.current;
    if (!tokenClient) {
      showGoogleMessage('Google sign-in is still loading…', 2000);
      return;
    }

    if (googleAuthPendingRef.current) return;
    googleAuthPendingRef.current = true;
    showGoogleMessage('Signing in with Google…', 0);

    try {
      tokenClient.requestAccessToken({ prompt: 'select_account' });
    } catch {
      googleAuthPendingRef.current = false;
      showGoogleMessage('Google sign-in failed', 4000);
    }
  }

  function navTarget(pathname) {
    return { pathname, search: location.search };
  }

  return (
    <div className="app">
      <header className="topbar">
        <Link to={navTarget('/')} className="brand">
          rust-orderbook
        </Link>

        <nav className="nav" aria-label="Main navigation">
          <NavLink to={navTarget('/')} end className={navClass}>
            Orderbook
          </NavLink>
          <NavLink to={navTarget('/deposit')} className={navClass}>
            Deposit
          </NavLink>
          <NavLink to={navTarget('/withdraw')} className={navClass}>
            Withdraw
          </NavLink>
        </nav>

        <div className="identity">
          <label htmlFor="email">Email</label>
          <input
            id="email"
            name="email"
            type="email"
            autoComplete="email"
            spellCheck={false}
            value={email}
            onChange={(event) => handleEmailChange(event.target.value)}
          />
          <button
            type="button"
            className="icon-button"
            onClick={handleShuffleEmail}
            aria-label="Generate a new random email"
            title="New random email"
          >
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <polyline points="16 3 21 3 21 8" />
              <line x1="4" y1="20" x2="21" y2="3" />
              <polyline points="21 16 21 21 16 21" />
              <line x1="15" y1="15" x2="21" y2="21" />
              <line x1="4" y1="4" x2="9" y2="9" />
            </svg>
          </button>
          {showGoogleButton && (
            <button
              type="button"
              className="icon-button google-button"
              onClick={handleGoogleSignIn}
              aria-label="Sign in with Google"
              title="Sign in with Google"
            >
              <svg viewBox="0 0 48 48" aria-hidden="true">
                <path
                  fill="#EA4335"
                  d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"
                />
                <path
                  fill="#4285F4"
                  d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"
                />
                <path
                  fill="#FBBC05"
                  d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"
                />
                <path
                  fill="#34A853"
                  d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"
                />
              </svg>
            </button>
          )}
          {googleMessage && (
            <span className="google-hint" role="status">
              {googleMessage}
            </span>
          )}
        </div>
      </header>

      <div className="page">
        <Routes>
          <Route path="/" element={<OrderbookPage email={email} />} />
          <Route path="/chat" element={<ChatPage email={email} />} />
          <Route
            path="/deposit"
            element={<FundingPage key="deposit" email={email} mode="deposit" />}
          />
          <Route
            path="/withdraw"
            element={<FundingPage key="withdraw" email={email} mode="withdraw" />}
          />
          <Route path="*" element={<Navigate to={navTarget('/')} replace />} />
        </Routes>
      </div>

      <footer className="footer">
        <p className="footer-disclaimer">
          Paper trading demo · No real money · State resets on restart
        </p>
        <nav className="footer-links" aria-label="Footer navigation">
          <NavLink
            to={navTarget('/chat')}
            className={({ isActive }) =>
              isActive ? 'footer-link active' : 'footer-link'
            }
          >
            Chat
          </NavLink>
          <span className="footer-sep" aria-hidden="true">
            ·
          </span>
          <a
            className="footer-link"
            href="https://github.com/facutk/rust-orderbook#api-overview"
            target="_blank"
            rel="noopener noreferrer"
          >
            API
          </a>
          <span className="footer-sep" aria-hidden="true">
            ·
          </span>
          <a
            className="footer-link"
            href="https://github.com/facutk/rust-orderbook"
            target="_blank"
            rel="noopener noreferrer"
          >
            View on GitHub ↗
          </a>
        </nav>
      </footer>
    </div>
  );
}

export default function App() {
  useVersionCheck();

  return (
    <HashRouter>
      <AppLayout />
    </HashRouter>
  );
}
