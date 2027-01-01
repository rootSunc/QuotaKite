import assert from "node:assert/strict"
import childProcess from "node:child_process"
import { mkdtempSync, rmSync } from "node:fs"
import { syncBuiltinESMExports } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { setImmediate } from "node:timers/promises"
import test from "node:test"
import { QuotaKite } from "../opencode-switch.mjs"

const id = "ses_d31b21f2cffe8ft1765EHITMOW"
const model = { providerID: "opencode-go", modelID: "sample" }

function fixture(t) {
  const directory = mkdtempSync(join(tmpdir(), "qk-test-"))
  const env = {
    QUOTAKITE_RESUME: id,
    QUOTAKITE_PROMPT: "Continue the sample",
    QUOTAKITE_SERVICE: model.providerID,
    QUOTAKITE_SESSION: directory,
  }
  const old = { ...process.env }
  Object.assign(process.env, env)
  t.after(() => {
    for (const key of Object.keys(env)) {
      if (old[key] === undefined) delete process.env[key]
      else process.env[key] = old[key]
    }
    rmSync(directory, { recursive: true, force: true })
  })
  const info = { id, directory }
  const user = { role: "user", agent: "plan", model }
  const calls = []
  const session = {
    get: async () => ({ data: info }),
    messages: async () => ({ data: [{ info: user }, { info: { role: "assistant" } }] }),
    promptAsync: async (request) => calls.push(request),
  }
  return { info, user, calls, load: () => QuotaKite({ directory, client: { session } }) }
}

async function observe(t) {
  const { load, info } = fixture(t)
  delete process.env.QUOTAKITE_RESUME
  const calls = []
  t.mock.method(childProcess, "execFileSync", (_, [, name], options) => {
    calls.push([name, JSON.parse(options.input)])
  })
  syncBuiltinESMExports()
  t.after(() => {
    t.mock.restoreAll()
    syncBuiltinESMExports()
  })
  const hooks = await load()
  const prompt = (provider = model.providerID) => hooks["chat.message"]({ sessionID: id, model: { ...model, providerID: provider } })
  const event = (type, fields) => hooks.event({ event: { type, properties: { sessionID: id, ...fields } } })
  await prompt()
  return { calls, prompt, event, cwd: info.directory }
}

const quota = {
  name: "APIError",
  data: { statusCode: 402, responseBody: JSON.stringify({ error: { code: "quota_exceeded", message: "private details" } }) },
}

test("a terminal quota error is reported only at idle, without the response body", async (t) => {
  const { event, calls, cwd } = await observe(t)
  await event("session.error", { error: quota })
  assert.equal(calls.length, 1)
  await event("session.status", { status: { type: "idle" } })
  assert.deepEqual(calls.at(-1), ["openCodeIdle", { sessionID: id, cwd, failure: "quota" }])
})

test("a bare 429 needs a quota check, while auth, cancellation and server failures do not", async (t) => {
  const { event, prompt, calls } = await observe(t)
  for (const [statusCode, failure] of [[429, "check"], [401, undefined], [403, undefined], [503, undefined]]) {
    await prompt()
    await event("session.error", { error: { name: "APIError", data: { statusCode, message: "quota_exceeded" } } })
    await event("session.idle")
    assert.equal(calls.at(-1)[1].failure, failure)
  }
  await prompt()
  await event("session.error", { error: { name: "MessageAbortedError" } })
  await event("session.idle")
  assert.equal(calls.at(-1)[1].failure, undefined)
})

test("a new prompt, another session or a different provider cannot inherit a quota failure", async (t) => {
  const { event, prompt, calls } = await observe(t)
  await event("session.error", { error: quota })
  await prompt()
  await event("session.error", { error: quota, sessionID: "child" })
  await event("session.idle")
  assert.equal(calls.at(-1)[1].failure, undefined)
  await prompt("another")
  await event("session.error", { error: quota })
  await event("session.idle")
  assert.equal(calls.at(-1)[0], "reset")
})

test("only extended quota retries trigger a live check, invalidated on activity", async (t) => {
  const { event, calls } = await observe(t)
  const retry = (attempt, message) => event("session.status", { status: { type: "retry", attempt, message } })
  await retry(1, "Rate limit exceeded")
  await retry(3, "Server unavailable")
  assert.equal(calls.length, 1)
  await retry(3, "Your monthly quota has been exceeded")
  assert.equal(calls.at(-1)[0], "openCodeRetry")
  await event("session.status", { status: { type: "busy" } })
  assert.equal(calls.at(-1)[0], "openCodeBusy")
  await event("session.idle")
  assert.equal(calls.at(-1)[1].failure, undefined)
})

test("a reload resumes the original session only once and keeps its model and agent", async (t) => {
  const { load, calls } = fixture(t)
  const hooks = await load()
  await load()
  await setImmediate()
  assert.deepEqual(calls, [
    { path: { id }, body: { model, agent: "plan", parts: [{ type: "text", text: "Continue the sample" }] } },
  ])
  const output = { env: {} }
  await hooks["shell.env"]({}, output)
  assert.equal(output.env.QUOTAKITE_OPEN_CODE_KEY, "")
})

for (const [name, change] of [
  ["a subagent", ({ info }) => { info.parentID = "parent" }],
  ["a different session", ({ info }) => { info.id = "different" }],
  ["another project", ({ info }) => { info.directory = "different" }],
  ["a different provider", ({ user }) => { user.model = { ...model, providerID: "other" } }],
]) {
  test("does not send a continuation to " + name, async (t) => {
    const sample = fixture(t)
    change(sample)
    await sample.load()
    await setImmediate()
    assert.deepEqual(sample.calls, [])
  })
}
