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

  it("explains a refused account instead of offering a pointless sign-in", () => {
    // Spec §6.5. The user IS signed in; only an operator can enable the
    // account, so a sign-in button would send them round a loop with no exit.
    renderWith({
      state: "cloud_access_not_enabled",
      signedIn: true,
      username: "ragnar-athena",
      message: "UsagePal Cloud is in a private test. You're signed in, but this account hasn't been enabled for syncing yet.",
    })
    expect(screen.getByText(/private test/i)).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /sign in with github/i })).not.toBeInTheDocument()
    expect(screen.getByText(/cloud access not enabled/i)).toBeInTheDocument()
  })

  it("asks for a sign-in again when the credential died", () => {
    renderWith({ state: "sign_in_required", signedIn: true })
    expect(screen.getByRole("button", { name: /sign in with github/i })).toBeInTheDocument()
  })

  it("says plainly that turning sync off deletes nothing", () => {
    // The handoff rule that disabling sync never deletes anything is invisible
    // unless the UI says so.
    renderWith({ state: "synced", signedIn: true, syncEnabled: true })
    expect(screen.getByText(/nothing is deleted/i)).toBeInTheDocument()
  })

  it("warns that the username and counts become public", () => {
    renderWith()
    expect(screen.getByText(/will be public/i)).toBeInTheDocument()
  })

  it("passes the toggle change through", async () => {
    renderWith({ state: "synced", signedIn: true, syncEnabled: false })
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

  it("cannot sync on demand while sync is switched off", () => {
    renderWith({ state: "local_only", signedIn: true, syncEnabled: false })
    expect(screen.getByRole("button", { name: /sync now/i })).toBeDisabled()
  })

  it("cannot start a second sync while one is running", () => {
    renderWith({ state: "syncing", signedIn: true, syncEnabled: true })
    expect(screen.getByRole("button", { name: /sync now/i })).toBeDisabled()
  })

  it("signs out without implying data loss", async () => {
    renderWith({ state: "synced", signedIn: true, syncEnabled: true })
    await userEvent.click(screen.getByRole("button", { name: /sign out/i }))
    expect(state.signOutMock).toHaveBeenCalled()
  })

  it("distinguishes offline from a real failure", () => {
    renderWith({ state: "offline", signedIn: true, syncEnabled: true })
    expect(screen.getByText("Offline")).toBeInTheDocument()
    renderWith({ state: "sync_failed", signedIn: true, syncEnabled: true })
    expect(screen.getByText("Sync failed")).toBeInTheDocument()
  })
})
