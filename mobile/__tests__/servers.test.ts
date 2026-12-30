// The same tests as the desktop copy's (desktop/test/servers.test.mjs).
import { cleanServer, findIssuer, savedIssuer, serverName, OFFICIAL_ISSUER, OFFICIAL_SERVER } from '../src/servers';

const says = (body: any, ok = true) => async () => ({ ok, json: async () => body });

test('addresses are cleaned up', () => {
  expect(cleanServer('')).toBe(OFFICIAL_SERVER);
  expect(cleanServer(' quple.example.com/ ')).toBe('https://quple.example.com');
  expect(cleanServer('http://127.0.0.1:8090')).toBe('http://127.0.0.1:8090');
  expect(cleanServer('http://MEET.quineglobal.com.')).toBe(OFFICIAL_SERVER);
  for (const bad of ['javascript:alert(1)', 'https://meet.quineglobal.com@evil.example', 'https://a.example/?q', 'https://a.example\\@b', 'ftp://a.example']) {
    expect(() => cleanServer(bad)).toThrow();
  }
});

test("a server's name keeps its port", () => {
  expect(serverName('https://quple.example.com')).toBe('quple.example.com');
  expect(serverName('http://127.0.0.1:8090')).toBe('127.0.0.1:8090');
});

test('the official server always signs in with Quine, without asking', async () => {
  const never = () => Promise.reject(new Error('asked'));
  expect(await findIssuer(OFFICIAL_SERVER, never)).toBe(OFFICIAL_ISSUER);
  expect(savedIssuer(OFFICIAL_SERVER, 'https://evil.example')).toBe(OFFICIAL_ISSUER);
});

test('another server says where to sign in', async () => {
  const asked: string[] = [];
  const issuer = await findIssuer('https://quple.example.com', async (url: string) => {
    asked.push(url);
    return { ok: true, json: async () => ({ issuer: 'https://id.example.com/realms/x/' }) };
  });
  expect(issuer).toBe('https://id.example.com/realms/x');
  expect(asked).toEqual(['https://quple.example.com/.well-known/quple']);
});

test("another server can't ask for Quine sign-ins, except a local one", async () => {
  for (const issuer of [OFFICIAL_ISSUER, 'https://LOGIN.quineglobal.com.:443/realms/public']) {
    await expect(findIssuer('https://evil.example', says({ issuer }))).rejects.toThrow(/only Quine's own/);
  }
  expect(await findIssuer('http://127.0.0.1:8090', says({ issuer: OFFICIAL_ISSUER }))).toBe(OFFICIAL_ISSUER);
});

test('not a Quple server', async () => {
  await expect(findIssuer('https://a.example', says({}, false))).rejects.toThrow(/isn't a Quple server/);
  await expect(findIssuer('https://a.example', says({ issuer: 'nope' }))).rejects.toThrow(/isn't a Quple server/);
  await expect(findIssuer('https://a.example', async () => { throw new Error('offline'); })).rejects.toThrow(/Can't reach a\.example/);
});
