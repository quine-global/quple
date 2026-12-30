// How Quple signs in and polls. Which server it's on: servers.ts.

/** Quple's client at the identity server, shared with the desktop app. */
export const CLIENT_ID = 'quple';

/** Registered with the `quple` client; Info.plist claims the scheme. */
export const REDIRECT_URL = 'com.quineglobal.quple:/oauth';

/** How often to ask the signaling server for calls while the app is open. */
export const POLL_MS = 3000;
