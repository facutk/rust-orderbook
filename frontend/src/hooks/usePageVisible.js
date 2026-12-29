import { useSyncExternalStore } from 'react';

function subscribeToVisibility(callback) {
  document.addEventListener('visibilitychange', callback);
  return () => document.removeEventListener('visibilitychange', callback);
}

function getVisibilitySnapshot() {
  return document.visibilityState === 'visible';
}

export default function usePageVisible() {
  return useSyncExternalStore(
    subscribeToVisibility,
    getVisibilitySnapshot,
    () => true,
  );
}
