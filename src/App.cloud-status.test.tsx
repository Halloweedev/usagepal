import { render, waitFor } from "@testing-library/react"
import { describe, expect, it, vi, beforeEach } from "vitest"

/**
 * The cloud status subscription is wired up at all.
 *
 * This exists because it once wasn't. `listenForCloudStatus` was written,
 * exported, documented "Call once at app start" — and never called from
 * anywhere. Rust emitted `cloud:status` on every change and nothing listened, so
 * the store kept whatever it read on launch (its `hydrate` returns early once
 * `hydrated` is set). Signing in through the deep link left Settings → Cloud
 * still offering "Sign in with GitHub", with no Sign out button, until restart.
 *
 * Nothing about that failure was visible to a type checker or to any other test,
 * which is exactly why it needs one of its own.
 */
const h = vi.hoisted(() => ({
  listen: vi.fn(),
  unlisten: vi.fn(),
}))

vi.mock("@/stores/app-cloud-store", () => ({
  listenForCloudStatus: h.listen,
}))

// The three window roots are irrelevant here and expensive to mount.
vi.mock("@/components/app/main-app", () => ({ MainApp: () => <div>main</div> }))
vi.mock("@/components/onboarding/onboarding-app", () => ({ OnboardingApp: () => <div>setup</div> }))
vi.mock("@/components/whats-new/whats-new-app", () => ({ WhatsNewApp: () => <div>whats-new</div> }))

const { App } = await import("@/App")

beforeEach(() => {
  h.listen.mockReset()
  h.unlisten.mockReset()
  h.listen.mockResolvedValue(h.unlisten)
  window.location.hash = ""
})

describe("App cloud status subscription", () => {
  it("subscribes on mount", async () => {
    render(<App />)
    await waitFor(() => expect(h.listen).toHaveBeenCalledTimes(1))
  })

  it("unsubscribes on unmount", async () => {
    const view = render(<App />)
    await waitFor(() => expect(h.listen).toHaveBeenCalledTimes(1))
    view.unmount()
    await waitFor(() => expect(h.unlisten).toHaveBeenCalledTimes(1))
  })

  /**
   * The subscription is asynchronous, so a window that closes while it is still
   * attaching would otherwise leak it onto a dead component.
   */
  it("drops a subscription that arrives after unmount", async () => {
    let resolve!: (fn: () => void) => void
    h.listen.mockReturnValue(new Promise<() => void>((r) => { resolve = r }))

    const view = render(<App />)
    view.unmount()
    resolve(h.unlisten)

    await waitFor(() => expect(h.unlisten).toHaveBeenCalledTimes(1))
  })

  /** Every window needs the state, not just the one showing the cloud section. */
  it.each([
    ["#/setup"],
    ["#/whats-new"],
    [""],
  ])("subscribes on the %s window too", async (hash) => {
    window.location.hash = hash
    render(<App />)
    await waitFor(() => expect(h.listen).toHaveBeenCalledTimes(1))
  })
})
