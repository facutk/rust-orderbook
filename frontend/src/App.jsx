import { useState } from 'react';
import {
  HashRouter,
  Navigate,
  NavLink,
  Route,
  Routes,
} from 'react-router';
import { generateRandomEmail } from './lib/identity';
import ChatPage from './pages/ChatPage';
import OrderbookPage from './pages/OrderbookPage';

function navClass({ isActive }) {
  return isActive ? 'nav-link active' : 'nav-link';
}

export default function App() {
  const [email, setEmail] = useState(generateRandomEmail);

  return (
    <HashRouter>
      <div className="app">
        <header className="topbar">
          <span className="brand">rust-orderbook</span>

          <nav className="nav" aria-label="Main navigation">
            <NavLink to="/" end className={navClass}>
              Orderbook
            </NavLink>
            <NavLink to="/chat" className={navClass}>
              Chat
            </NavLink>
          </nav>

          <label className="identity" htmlFor="email">
            <span>Email</span>
            <input
              id="email"
              name="email"
              type="email"
              autoComplete="email"
              spellCheck={false}
              value={email}
              onChange={(event) => setEmail(event.target.value)}
            />
          </label>
        </header>

        <div className="page">
          <Routes>
            <Route path="/" element={<OrderbookPage email={email} />} />
            <Route path="/chat" element={<ChatPage email={email} />} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Routes>
        </div>

        <footer className="footer">
          <a
            href="https://github.com/facutk/rust-orderbook"
            target="_blank"
            rel="noopener noreferrer"
          >
            View on GitHub ↗
          </a>
        </footer>
      </div>
    </HashRouter>
  );
}
