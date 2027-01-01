// Loaded through OPENCODE_CONFIG_CONTENT for one interactive process only.
// Keep prompts, tool output and credentials out of the hook payload.
import { execFileSync } from "node:child_process"
import { closeSync, openSync } from "node:fs"
import { join } from "node:path"

// Never infer exhaustion from a prompt, assistant output or a bare HTTP 429.
function quotaFailure(error) {
  const data = error?.data
  if (error?.name !== "APIError" || ![402, 429].includes(data?.statusCode)) return
  try {
    const body = JSON.parse(data.responseBody)
    const details = body.error ?? body
    const codes = ["quota_exceeded", "insufficient_quota", "usage_limit_reached", "usage_limit_exceeded"]
    if (codes.includes(details.code) || codes.includes(details.type)) return "quota"
  } catch {
    // Some services only supply a status. Ask the launcher for a live reading.
  }
  return "check"
}

export const QuotaKite = async ({ directory, client }) => {
  let active
  let failure
  let retrying = false
  const children = new Set()
  const send = (name, sessionID, failure) => {
    try {
      execFileSync(process.env.QUOTAKITE_HOOK, ["--quota-hook", name], {
        input: JSON.stringify({ sessionID, cwd: directory, failure }),
        stdio: ["pipe", "ignore", "ignore"],
        timeout: 5000,
        windowsHide: true,
      })
    } catch {
      // A missing launcher must never block a user's prompt.
    }
  }
  // The TUI can route --prompt to a new chat while restoring a session.
  // Address the existing session explicitly and claim this launch only once.
  const resume = process.env.QUOTAKITE_RESUME
  if (resume && process.env.QUOTAKITE_PROMPT) {
    setImmediate(async () => {
      try {
        closeSync(openSync(join(process.env.QUOTAKITE_SESSION, "resuming"), "wx", 0o600))
        const path = { id: resume }
        const { data: session } = await client.session.get({ path })
        if (session?.id !== resume || session.parentID || session.directory !== directory || active) return
        const { data: messages } = await client.session.messages({ path })
        const previous = messages?.findLast(({ info }) => info.role === "user")?.info
        if (!previous || previous.model?.providerID !== process.env.QUOTAKITE_SERVICE || active) return
        await client.session.promptAsync({
          path,
          body: {
            parts: [{ type: "text", text: process.env.QUOTAKITE_PROMPT }],
            model: previous.model,
            agent: previous.agent,
          },
        })
      } catch {
        // Leave the conversation open for manual input if the client refuses the request.
      }
    })
  }
  return {
    "shell.env": async (_, output) => {
      output.env.QUOTAKITE_OPEN_CODE_KEY = ""
      output.env.QUOTAKITE_PROMPT = ""
      output.env.QUOTAKITE_RESUME = ""
    },
    "chat.message": async ({ sessionID, model }) => {
      if (children.has(sessionID)) return
      failure = undefined
      retrying = false
      active = model?.providerID === process.env.QUOTAKITE_SERVICE ? sessionID : undefined
      send(active ? "openCodePrompt" : "reset", active)
    },
    event: async ({ event: { type, properties } }) => {
      if (type === "session.created") {
        const { id, parentID } = properties.info
        if (parentID) children.add(id)
        else if (active && id !== active) {
          active = undefined
          send("reset")
        }
      }
      if (!active || properties?.sessionID !== active) return
      const status = type === "session.status" ? properties.status : undefined
      if (type === "session.error") {
        failure = quotaFailure(properties.error)
      } else if (status?.type === "retry") {
        // OpenCode can retry indefinitely. Only check quota during a long
        // backoff and invalidate the check as soon as execution resumes.
        if ((status.attempt >= 3 || status.next - Date.now() >= 10000) &&
            /quota|usage limit|rate.?limit|429|额度|用量上限/i.test(status.message)) {
          retrying = true
          send("openCodeRetry", active)
        }
      } else if (status?.type === "busy") {
        failure = undefined
        if (retrying) send("openCodeBusy", active)
        retrying = false
      } else if (type === "session.idle" || status?.type === "idle") {
        send("openCodeIdle", active, failure)
        retrying = false
        failure = undefined
      } else if (type === "session.deleted") {
        active = undefined
        send("reset")
      }
    },
  }
}
