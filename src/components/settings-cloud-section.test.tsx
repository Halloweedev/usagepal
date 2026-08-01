import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { CloudStatus } from "@/bindings"

const state = vi.hoisted(() => ({
  signInMock: vi.fn(),
  signOutMock: vi.fn(),
  setSyncEnabledMock: vi.fn(),
  syncNowMock: vi.fn(),
  store: {
    status: {} as CloudStatus,
    hydrate: vi.fn().mockResolvedValue(undefined),
    signIn: (...a: unknown[]) => state.signInMock(...a),
    signOut: (...a: unknown[]) => state.signOutMock(...a),
    setSyncEnabled: (...a: unknown[]) => state.setSyncEnabledMock(...a),
    syncNow: (...a: unknown[]) => state.syncNowMock(...a),
  },
}))

vi.mock("@/stores/app-cloud-store", () => ({
  useAppCloudStore: (selector: (s: typeof state.store) => unknown) => selector(state.store),
}))

const opener = vi.hoisted(() => ({ openUrlMock: vi.fn() }))
vi.mock("@tauri-apps/plugin-opener", () => ({
  openUrl: (...a: unknown[]) => opener.openUrlMock(...a),
}))

import { SettingsCloudSection } from "./settings-cloud-section"

const BASE: CloudStatus = {
  state: "local_only",
  syncEnabled: false,
  signedIn: false,
  username: null,
  displayName: null,
  avatar: null,
  avatarSeed: null,
  isPrivate: true,
  lastSyncAt: null,
  message: null,
}

function renderWith(overrides: Partial<CloudStatus> = {}) {
  state.store.status = { ...BASE, ...overrides }
  return render(<SettingsCloudSection />)
}

/**
 * Signed in, the section is one card and everything else lives behind it. These
 * tests click the card rather than reaching for controls the user cannot see,
 * so they keep describing what someone actually does.
 */
async function openAccount() {
  await userEvent.click(screen.getByRole("button", { name: /cloud account/i }))
}

describe("SettingsCloudSection", () => {
  beforeEach(() => {
    state.signInMock.mockReset()
    state.signOutMock.mockReset()
    state.setSyncEnabledMock.mockReset()
    state.syncNowMock.mockReset()
  })

  it("offers a sign-in when there is no account", () => {
    renderWith()
    expect(screen.getByRole("button", { name: /sign in with github/i })).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /sign out/i })).not.toBeInTheDocument()
  })

  it("explains a refused account instead of offering a pointless sign-in", async () => {
    // Spec §6.5. The user IS signed in; only an operator can enable the
    // account, so a sign-in button would send them round a loop with no exit.
    renderWith({
      state: "cloud_access_not_enabled",
      signedIn: true,
      username: "ragnar-athena",
      message: "UsagePal Cloud is in a private test. You're signed in, but this account hasn't been enabled for syncing yet.",
    })
    // The state label stays on the section itself; the explanation is inside.
    expect(screen.getByText(/cloud access not enabled/i)).toBeInTheDocument()
    await openAccount()
    expect(screen.getByText(/private test/i)).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /sign in with github/i })).not.toBeInTheDocument()
  })

  it("asks for a sign-in again when the credential died", async () => {
    renderWith({ state: "sign_in_required", signedIn: true })
    await openAccount()
    expect(screen.getByRole("button", { name: /sign in with github/i })).toBeInTheDocument()
  })

  it("says plainly that turning sync off deletes nothing", async () => {
    // The handoff rule that disabling sync never deletes anything is invisible
    // unless the UI says so.
    renderWith({ state: "synced", signedIn: true, syncEnabled: true })
    await openAccount()
    expect(screen.getByText(/nothing is deleted/i)).toBeInTheDocument()
  })

  it("warns that the username and counts become public", () => {
    renderWith()
    expect(screen.getByText(/will be public/i)).toBeInTheDocument()
  })

  it("passes the toggle change through", async () => {
    renderWith({ state: "synced", signedIn: true, syncEnabled: false })
    await openAccount()
    await userEvent.click(screen.getByRole("checkbox", { name: /share my usage/i }))
    expect(state.setSyncEnabledMock).toHaveBeenCalledWith(true)
  })

  it("shows when the account last synced", () => {
    renderWith({ state: "synced", signedIn: true, syncEnabled: true, lastSyncAt: 1753800000000 })
    expect(screen.getByText(/^Last synced: /)).toBeInTheDocument()
    expect(screen.queryByText(/Last synced: Never/)).not.toBeInTheDocument()
  })

  it("says Never rather than a bogus date when nothing has synced", () => {
    renderWith({ state: "cloud_on", signedIn: true, syncEnabled: true, lastSyncAt: null })
    expect(screen.getByText(/Last synced: Never/)).toBeInTheDocument()
  })

  it("cannot sync on demand while sync is switched off", async () => {
    renderWith({ state: "local_only", signedIn: true, syncEnabled: false })
    await openAccount()
    expect(screen.getByRole("button", { name: /sync now/i })).toBeDisabled()
  })

  it("cannot start a second sync while one is running", async () => {
    renderWith({ state: "syncing", signedIn: true, syncEnabled: true })
    await openAccount()
    expect(screen.getByRole("button", { name: /sync now/i })).toBeDisabled()
  })

  it("signs out without implying data loss", async () => {
    renderWith({ state: "synced", signedIn: true, syncEnabled: true })
    await openAccount()
    await userEvent.click(screen.getByRole("button", { name: /sign out/i }))
    expect(state.signOutMock).toHaveBeenCalled()
  })

  it("distinguishes offline from a real failure", () => {
    renderWith({ state: "offline", signedIn: true, syncEnabled: true })
    expect(screen.getByText("Offline")).toBeInTheDocument()
    renderWith({ state: "sync_failed", signedIn: true, syncEnabled: true })
    expect(screen.getByText("Sync failed")).toBeInTheDocument()
  })

  /**
   * The two addresses used to be printed as body text — "Change your picture
   * and visibility at usagepal.com/account · your public profile is
   * usagepal.com/u/<name>" — in a desktop app, where nothing in a paragraph is
   * clickable and the only way to follow one was to retype it into a browser.
   */
  describe("the places this links out to", () => {
    beforeEach(() => opener.openUrlMock.mockReset())

    it("opens account settings on the web", async () => {
      renderWith({ signedIn: true, state: "synced", username: "halloweedev" })
      await openAccount()
      await userEvent.click(screen.getByRole("button", { name: /picture and visibility/i }))
      expect(opener.openUrlMock).toHaveBeenCalledWith("https://usagepal.com/account")
    })

    it("opens the public profile at the account's username", async () => {
      renderWith({ signedIn: true, state: "synced", username: "halloweedev" })
      await openAccount()
      await userEvent.click(screen.getByRole("button", { name: /your public profile/i }))
      expect(opener.openUrlMock).toHaveBeenCalledWith("https://usagepal.com/u/halloweedev")
    })

    it("offers no profile link before the account has a username", async () => {
      renderWith({ signedIn: true, state: "cloud_on", username: null })
      await openAccount()
      expect(screen.queryByRole("button", { name: /your public profile/i })).not.toBeInTheDocument()
    })

    it("prints no url the reader would have to retype", async () => {
      const { container } = renderWith({
        signedIn: true, state: "synced", username: "halloweedev",
      })
      await openAccount()
      // Any TLD, not the one we happen to ship. This asserted `usagepal\.app`
      // until the domain became .com, at which point it passed for the wrong
      // reason — nothing in the pane said `.app` any more, so it would have
      // stayed green with a bare URL printed in full.
      expect(container.textContent).not.toMatch(/usagepal\.\w+/)
    })

    it("keeps both links out of a signed-out pane", () => {
      renderWith({ signedIn: false, state: "local_only" })
      expect(screen.queryByRole("button", { name: /picture and visibility/i })).not.toBeInTheDocument()
    })
  })

  /**
   * The section is one card, and the point of it is what is NOT on the page:
   * seven permanent rows of controls nobody adjusts in passing, on a Settings
   * page that is already long.
   */
  describe("the account card", () => {
    it("keeps the controls off the page until asked", () => {
      renderWith({ signedIn: true, state: "synced", syncEnabled: true, username: "halloweedev" })
      expect(screen.queryByRole("checkbox", { name: /share my usage/i })).not.toBeInTheDocument()
      expect(screen.queryByRole("button", { name: /sync now/i })).not.toBeInTheDocument()
      expect(screen.queryByRole("button", { name: /sign out/i })).not.toBeInTheDocument()
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    })

    it("still shows who is signed in and when it last synced", () => {
      renderWith({
        signedIn: true, state: "synced", username: "halloweedev", lastSyncAt: 1753800000000,
      })
      expect(screen.getByText("halloweedev")).toBeInTheDocument()
      expect(screen.getByText(/^Last synced: /)).toBeInTheDocument()
    })

    it("opens a dialog when clicked", async () => {
      renderWith({ signedIn: true, state: "synced", syncEnabled: true, username: "halloweedev" })
      await openAccount()
      expect(screen.getByRole("dialog")).toBeInTheDocument()
      expect(screen.getByRole("checkbox", { name: /share my usage/i })).toBeInTheDocument()
      expect(screen.getByRole("button", { name: /sign out/i })).toBeInTheDocument()
    })

    it("closes on Escape", async () => {
      renderWith({ signedIn: true, state: "synced", syncEnabled: true, username: "halloweedev" })
      await openAccount()
      await userEvent.keyboard("{Escape}")
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    })

    it("does not hide signing in behind a card there is no account for", () => {
      // Signed out there is nothing to name, and sign-in is the whole point of
      // the section — it should not cost two clicks.
      renderWith({ signedIn: false, state: "local_only" })
      expect(screen.queryByRole("button", { name: /cloud account/i })).not.toBeInTheDocument()
      expect(screen.getByRole("button", { name: /sign in with github/i })).toBeInTheDocument()
      expect(screen.getByRole("checkbox", { name: /share my usage/i })).toBeInTheDocument()
    })
  })
})
