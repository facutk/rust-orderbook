import { useState } from 'react';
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

export default function App() {
  const [email, setEmail] = useState(generateRandomEmail);
  const [message, setMessage] = useState('');
  const [sending, setSending] = useState(false);
  const [feedback, setFeedback] = useState(null);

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
          disabled={sending || !email.trim() || !message.trim()}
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
