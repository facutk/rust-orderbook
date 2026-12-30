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
import { generateRandomEmail } from './lib/identity';
import ChatPage from './pages/ChatPage';
import FundingPage from './pages/FundingPage';
import OrderbookPage from './pages/OrderbookPage';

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
  const initialEmailRef = useRef(email);
  const previousSearchRef = useRef(location.search);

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

  function handleShuffleEmail() {
    const nextEmail = generateRandomEmail();
    const nextUrl = new URL(window.location.href);
    nextUrl.hash = `${location.pathname}${emailSearch(nextEmail)}`;
    window.history.replaceState(window.history.state, '', nextUrl);
    window.location.reload();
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
