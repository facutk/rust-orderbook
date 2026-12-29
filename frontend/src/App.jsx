import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import {
  adjectives,
  animals,
  uniqueNamesGenerator,
} from 'unique-names-generator';

function generateRandomEmail() {
  const handle = uniqueNamesGenerator({
    dictionaries: [adjectives, animals],
    separator: '.',
    style: 'lowerCase',
  });
  const number = Math.floor(Math.random() * 90) + 10;
  return `${handle}${number}@example.com`;
}

function formatTime(timestamp) {
  return new Date(timestamp).toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
  });
}

function mergeMessages(current, incoming) {
  const byId = new Map(current.map((item) => [item.id, item]));

  for (const item of incoming) {
    byId.set(item.id, item);
  }

  return [...byId.values()].sort((a, b) => a.id - b.id);
}

function subscribeToVisibility(callback) {
  document.addEventListener('visibilitychange', callback);
  return () => document.removeEventListener('visibilitychange', callback);
}

function getVisibilitySnapshot() {
  return document.visibilityState === 'visible';
}

function usePageVisible() {
  return useSyncExternalStore(
    subscribeToVisibility,
    getVisibilitySnapshot,
    () => true,
  );
}

export default function App() {
  const [email, setEmail] = useState(generateRandomEmail);
  const [message, setMessage] = useState('');
  const [messages, setMessages] = useState([]);
  const [sending, setSending] = useState(false);
  const [feedback, setFeedback] = useState(null);
  const messagesRef = useRef(null);
  const isPageVisible = usePageVisible();

  useEffect(() => {
    if (!isPageVisible) return;

    let cancelled = false;

    async function loadHistory() {
      try {
        const response = await fetch('/api/messages');
        if (!response.ok) throw new Error(`HTTP ${response.status}`);

        const history = await response.json();
        if (!cancelled) {
          setMessages((current) => mergeMessages(current, history));
        }
      } catch (error) {
        if (!cancelled) {
          console.error('Failed to load messages:', error);
        }
      }
    }

    loadHistory();

    const eventSource = new EventSource('/api/events');

    eventSource.onopen = () => {
      loadHistory();
    };

    eventSource.onmessage = (event) => {
      try {
        const incoming = JSON.parse(event.data);
        if (!cancelled) {
          setMessages((current) => mergeMessages(current, [incoming]));
        }
      } catch (error) {
        console.error('Failed to parse message event:', error);
      }
    };

    return () => {
      cancelled = true;
      eventSource.close();
    };
  }, [isPageVisible]);

  useEffect(() => {
    const container = messagesRef.current;
    if (container) {
      container.scrollTop = container.scrollHeight;
    }
  }, [messages]);

  async function handleSubmit(event) {
    event.preventDefault();

    const trimmedEmail = email.trim();
    const trimmedMessage = message.trim();

    if (!trimmedEmail || !trimmedMessage) {
      setFeedback({ type: 'error', text: 'Email and message are required.' });
      return;
    }

    setSending(true);
    setFeedback(null);

    try {
      const response = await fetch('/api/message', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email: trimmedEmail, message: trimmedMessage }),
      });

      if (!response.ok) {
        const body = await response.json().catch(() => null);
        throw new Error(body?.error ?? `HTTP ${response.status}`);
      }

      setMessage('');
      setFeedback({ type: 'success', text: 'Message sent.' });
    } catch (error) {
      setFeedback({ type: 'error', text: `Failed to send: ${error.message}` });
    } finally {
      setSending(false);
    }
  }

  const trimmedEmail = email.trim();

  return (
    <main className="card">
      <h1>Chat</h1>

      <label className="field" htmlFor="email">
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

      <div
        className="messages"
        aria-label="Messages"
        aria-live="polite"
        ref={messagesRef}
      >
        {messages.length === 0 ? (
          <p className="messages-empty">No messages yet. Say hi!</p>
        ) : (
          messages.map((item) => {
            const createdAt = new Date(item.created_at);
            const isOwn = item.email === trimmedEmail;

            return (
              <article
                key={item.id}
                className={isOwn ? 'message own' : 'message'}
              >
                <header className="message-meta">
                  <span className="message-email">{item.email}</span>
                  <time
                    dateTime={createdAt.toISOString()}
                    title={createdAt.toLocaleString()}
                  >
                    {formatTime(item.created_at)}
                  </time>
                </header>
                <p className="message-text">{item.message}</p>
              </article>
            );
          })
        )}
      </div>

      <form className="composer" onSubmit={handleSubmit}>
        <input
          id="message"
          name="message"
          type="text"
          aria-label="Message"
          placeholder="Type a message"
          autoComplete="off"
          value={message}
          onChange={(event) => {
            setMessage(event.target.value);
            setFeedback(null);
          }}
        />
        <button
          type="submit"
          disabled={sending || !trimmedEmail || !message.trim()}
        >
          {sending ? 'Sending…' : 'Send'}
        </button>
      </form>

      {feedback && (
        <p
          className={feedback.type === 'error' ? 'error' : 'success'}
          role="status"
        >
          {feedback.text}
        </p>
      )}
    </main>
  );
}
