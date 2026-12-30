const GOOGLE_IDENTITY_SCRIPT_URL = 'https://accounts.google.com/gsi/client';
const GOOGLE_USERINFO_URL = 'https://openidconnect.googleapis.com/v1/userinfo';

let googleIdentityPromise = null;

export function loadGoogleIdentity() {
  if (window.google?.accounts?.oauth2) {
    return Promise.resolve(window.google);
  }
  if (googleIdentityPromise) {
    return googleIdentityPromise;
  }

  googleIdentityPromise = new Promise((resolve, reject) => {
    const existing = document.querySelector(
      `script[src="${GOOGLE_IDENTITY_SCRIPT_URL}"]`,
    );
    const script = existing ?? document.createElement('script');

    function handleLoad() {
      if (window.google?.accounts?.oauth2) {
        resolve(window.google);
      } else {
        googleIdentityPromise = null;
        reject(new Error('Google Identity Services unavailable'));
      }
    }

    function handleError() {
      googleIdentityPromise = null;
      reject(new Error('Failed to load Google Identity Services'));
    }

    script.addEventListener('load', handleLoad, { once: true });
    script.addEventListener('error', handleError, { once: true });

    if (!existing) {
      script.src = GOOGLE_IDENTITY_SCRIPT_URL;
      script.async = true;
      script.defer = true;
      document.head.appendChild(script);
    }
  });

  return googleIdentityPromise;
}

export async function fetchGoogleEmail(accessToken) {
  const response = await fetch(GOOGLE_USERINFO_URL, {
    headers: { Authorization: `Bearer ${accessToken}` },
  });
  if (!response.ok) {
    throw new Error(`Google userinfo request failed with HTTP ${response.status}`);
  }

  const profile = await response.json();
  const email = typeof profile?.email === 'string' ? profile.email.trim() : '';
  if (!email) {
    throw new Error('Google account did not return an email address');
  }
  return email;
}
