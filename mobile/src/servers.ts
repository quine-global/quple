// Which Quple server the app is on. That's the one address people enter: the
// server says where to sign in (GET /.well-known/quple) and which Jitsi Meet
// its calls use. The desktop app has a copy (desktop/src/servers.js).

export const OFFICIAL_SERVER = 'https://meet.quineglobal.com';
export const OFFICIAL_ISSUER = 'https://login.quineglobal.com/realms/public';

// Strict on purpose: no credentials, query, fragment or backslash, so the
// host shown and checked is always the host contacted.
const URL_PATTERN = /^(https?):\/\/([a-z0-9.-]+|\[[0-9a-f:]+\])(:\d+)?(\/[^\s\\?#@]*)?$/i;

function hostname(url: string): string {
  const m = URL_PATTERN.exec(url);
  return m ? m[2].toLowerCase().replace(/\.$/, '') : '';
}

const isOfficial = (url: string) => hostname(url) === hostname(OFFICIAL_SERVER);
const isLocal = (url: string) => ['localhost', '127.0.0.1', '[::1]'].includes(hostname(url));

/** An address as typed, made a URL: https:// assumed; blank is the official server. */
export function cleanServer(typed: string): string {
  let url = typed.trim().replace(/\/+$/, '');
  if (!url) return OFFICIAL_SERVER;
  if (!url.includes('://')) url = `https://${url}`;
  if (!hostname(url)) throw new Error("That isn't a server address. It should look like quple.example.com");
  return isOfficial(url) ? OFFICIAL_SERVER : url;
}

/** The server's name, to tell people on different servers apart: "meet.quineglobal.com". */
export function serverName(url: string): string {
  const m = URL_PATTERN.exec(url);
  return m ? m[2].toLowerCase() + (m[3] || '') : url;
}

/** The saved settings' sign-in server; the official server's is never anything else. */
export function savedIssuer(serverUrl: string, saved?: string): string {
  return isOfficial(serverUrl) ? OFFICIAL_ISSUER : saved || OFFICIAL_ISSUER;
}

/** Asks a server where to sign in. */
export async function findIssuer(serverUrl: string, fetcher: (url: string) => Promise<any> = fetch): Promise<string> {
  // Built in, so signing in there doesn't depend on this request.
  if (isOfficial(serverUrl)) return OFFICIAL_ISSUER;
  let res;
  try {
    res = await fetcher(`${serverUrl}/.well-known/quple`);
  } catch {
    throw new Error(`Can't reach ${serverName(serverUrl)}`);
  }
  const body = res.ok ? await res.json().catch(() => null) : null;
  const issuer = body && typeof body.issuer === 'string' ? body.issuer.replace(/\/+$/, '') : '';
  if (!hostname(issuer)) throw new Error(`${serverName(serverUrl)} isn't a Quple server, or it needs updating`);
  // Whoever runs a server sees its users' tokens, and a Quine token would
  // work on the official server too. Local development is the exception.
  if (hostname(issuer) === hostname(OFFICIAL_ISSUER) && !isLocal(serverUrl)) {
    throw new Error(`${serverName(serverUrl)} asks for Quine sign-ins, which only Quine's own server may do`);
  }
  return issuer;
}
