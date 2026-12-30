// node --test desktop/test/*.test.mjs (the iPhone's: mobile/__tests__/servers.test.ts)
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanServer, findIssuer, savedIssuer, serverName, OFFICIAL_ISSUER, OFFICIAL_SERVER } from "../src/servers.js";

const says = (body, ok = true) => async () => ({ ok, json: async () => body });

test("addresses are cleaned up", () => {
  assert.equal(cleanServer(""), OFFICIAL_SERVER);
  assert.equal(cleanServer(" quple.example.com/ "), "https://quple.example.com");
  assert.equal(cleanServer("http://127.0.0.1:8090"), "http://127.0.0.1:8090");
  assert.equal(cleanServer("http://MEET.quineglobal.com."), OFFICIAL_SERVER);
  for (const bad of ["javascript:alert(1)", "https://meet.quineglobal.com@evil.example", "https://a.example/?q", "https://a.example\\@b", "ftp://a.example"]) {
    assert.throws(() => cleanServer(bad), undefined, bad);
  }
});

test("a server's name keeps its port", () => {
  assert.equal(serverName("https://quple.example.com"), "quple.example.com");
  assert.equal(serverName("http://127.0.0.1:8090"), "127.0.0.1:8090");
});

test("the official server always signs in with Quine, without asking", async () => {
  const never = () => assert.fail("asked");
  assert.equal(await findIssuer(OFFICIAL_SERVER, never), OFFICIAL_ISSUER);
  assert.equal(savedIssuer(OFFICIAL_SERVER, "https://evil.example"), OFFICIAL_ISSUER);
});

test("another server says where to sign in", async () => {
  const asked = [];
  const issuer = await findIssuer("https://quple.example.com", async (url) => {
    asked.push(url);
    return { ok: true, json: async () => ({ issuer: "https://id.example.com/realms/x/" }) };
  });
  assert.equal(issuer, "https://id.example.com/realms/x");
  assert.deepEqual(asked, ["https://quple.example.com/.well-known/quple"]);
});

test("another server can't ask for Quine sign-ins, except a local one", async () => {
  for (const issuer of [OFFICIAL_ISSUER, "https://LOGIN.quineglobal.com.:443/realms/public"]) {
    await assert.rejects(findIssuer("https://evil.example", says({ issuer })), /only Quine's own/);
  }
  assert.equal(await findIssuer("http://127.0.0.1:8090", says({ issuer: OFFICIAL_ISSUER })), OFFICIAL_ISSUER);
});

test("not a Quple server", async () => {
  await assert.rejects(findIssuer("https://a.example", says({}, false)), /isn't a Quple server/);
  await assert.rejects(findIssuer("https://a.example", says({ issuer: "nope" })), /isn't a Quple server/);
  await assert.rejects(findIssuer("https://a.example", async () => { throw new Error("offline"); }), /Can't reach a\.example/);
});
