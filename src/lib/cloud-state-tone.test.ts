import { describe, expect, it } from "vitest"
import { CLOUD_STATE_TONE } from "./cloud-state-tone"

/**
 * The state dot went unnoticed as a BLACK dot on the account avatar for as long
 * as it did because nothing here described what it should look like — the two
 * components rendering it were only ever asserted to render *a* dot.
 *
 * The healthy states used `bg-primary`, which is not a status colour: light
 * theme resolves it to near-black, dark theme to near-white. So the one state
 * meaning "everything is fine" wore whatever colour the chrome was wearing.
 */
describe("cloud state dot colours", () => {
  it("shows a working connection in green, not the chrome colour", () => {
    for (const state of ["cloud_on", "synced", "syncing"] as const) {
      expect(CLOUD_STATE_TONE[state], `${state} should read as healthy`)
        .toContain("bg-green-500")
    }
  })

  it("never paints a state with the text/button colour", () => {
    // --primary is body text and filled buttons. A status dot wearing it is
    // invisible as a status.
    for (const [state, tone] of Object.entries(CLOUD_STATE_TONE)) {
      expect(tone, `${state} must not use bg-primary`).not.toContain("bg-primary")
    }
  })

  it("keeps red for genuine failure only", () => {
    expect(CLOUD_STATE_TONE.sync_failed).toContain("bg-destructive")
    for (const state of ["sign_in_required", "cloud_access_not_enabled", "offline"] as const) {
      expect(CLOUD_STATE_TONE[state], `${state} is unfinished, not failed`)
        .not.toContain("bg-destructive")
    }
  })

  it("marks only the in-flight state as animated", () => {
    expect(CLOUD_STATE_TONE.syncing).toContain("animate-pulse")
    for (const [state, tone] of Object.entries(CLOUD_STATE_TONE)) {
      if (state !== "syncing") {
        expect(tone, `${state} is not in flight`).not.toContain("animate-pulse")
      }
    }
  })

  it("says nothing is uploading with a muted dot", () => {
    expect(CLOUD_STATE_TONE.local_only).toContain("bg-muted-foreground")
  })
})
