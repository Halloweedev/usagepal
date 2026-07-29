import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { CloudStatus } from "@/bindings"

const state = vi.hoisted(() => ({
  signInMock: vi.fn(),
  signOutMock: vi.fn(),
  syncNowMock: vi.fn(),
  popupMock: vi.fn().mockResolvedValue(undefined),
  menuNewMock: vi.fn(),
  itemsCreated: [] as { id?: string; text?: string; enabled?: boolean }[],
  store: {
    status: {} as CloudStatus,
    signIn: (...a: unknown[]) => state.signInMock(...a),
    signOut: (...a: unknown[]) => state.signOutMock(...a),
    syncNow: (...a: unknown[]) => state.syncNowMock(...a),
  },
}))

vi.mock("@tauri-apps/api/menu", () => ({
  Menu: {
    new: (...a: unknown[]) => {
      state.menuNewMock(...a)
      return Promise.resolve({ popup: state.popupMock, close: vi.fn().mockResolvedValue(undefined) })
    },
  },
  MenuItem: {
    new: (opts: { id?: string; text?: string; enabled?: boolean }) => {
      state.itemsCreated.push(opts)
      return Promise.resolve({ ...opts, close: vi.fn().mockResolvedValue(undefined) })
    },
  },
  PredefinedMenuItem: {
    new: () => Promise.resolve({ close: vi.fn().mockResolvedValue(undefined) }),
  },
}))
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }))
vi.mock("@/stores/app-cloud-store", () => ({
  useAppCloudStore: (selector: (s: typeof state.store) => unknown) => selector(state.store),
}))

import { AccountMenuButton } from "./account-menu"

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
  return render(<AccountMenuButton />)
}

describe("AccountMenuButton", () => {
  beforeEach(() => {
    state.signInMock.mockReset()
    state.signOutMock.mockReset()
    state.syncNowMock.mockReset()
    state.menuNewMock.mockReset()
    state.itemsCreated = []
  })

  it("falls back to the generated avatar when the account has no photo", () => {
    renderWith({ signedIn: true, avatar: null, avatarSeed: "u1" })
    expect(screen.getByTestId("pixel-avatar")).toBeInTheDocument()
    expect(screen.queryByTestId("account-photo")).not.toBeInTheDocument()
  })

  it("prefers the account photo when there is one", () => {
    // Spec §7.3 priority order: GitHub image first, generated avatar second.
    renderWith({ signedIn: true, avatar: "data:image/png;base64,AAA", avatarSeed: "u1" })
    expect(screen.getByTestId("account-photo")).toBeInTheDocument()
    expect(screen.queryByTestId("pixel-avatar")).not.toBeInTheDocument()
  })

  it("seeds the avatar from the account id, not the username", () => {
    // The reason §7.3 seeds by id: the avatar must survive both a rename and
    // the claiming of an anonymous account. Nothing else would catch a
    // regression to username-seeding.
    renderWith({ signedIn: true, avatarSeed: "u1", username: "ragnar-athena" })
    const first = screen.getByTestId("pixel-avatar").getAttribute("src")
    screen.getByTestId("pixel-avatar").remove()

    renderWith({ signedIn: true, avatarSeed: "u1", username: "nico" })
    expect(screen.getByTestId("pixel-avatar").getAttribute("src")).toBe(first)
  })

  it("draws a different avatar for a different account", () => {
    renderWith({ signedIn: true, avatarSeed: "u1" })
    const first = screen.getByTestId("pixel-avatar").getAttribute("src")
    screen.getByTestId("pixel-avatar").remove()

    renderWith({ signedIn: true, avatarSeed: "u2" })
    expect(screen.getByTestId("pixel-avatar").getAttribute("src")).not.toBe(first)
  })

  it("only ever renders a local image source", () => {
    // The app's CSP is `img-src 'self' data: blob:`. A remote URL here would
    // silently fail to render, which is why Rust downloads it first.
    renderWith({ signedIn: true, avatar: "data:image/png;base64,AAA", avatarSeed: "u1" })
    expect(screen.getByTestId("account-photo").getAttribute("src")).toMatch(/^data:/)
  })

  it("signs in directly rather than opening a one-item menu", async () => {
    renderWith({ signedIn: false })
    await userEvent.click(screen.getByRole("button", { name: /^sign in$/i }))
    expect(state.signInMock).toHaveBeenCalled()
    expect(state.menuNewMock).not.toHaveBeenCalled()
  })

  it("shows no state dot when signed out", () => {
    renderWith({ signedIn: false })
    expect(screen.queryByTestId("cloud-state-dot")).not.toBeInTheDocument()
  })

  it("mutes the entry when cloud is switched off but keeps the account", () => {
    renderWith({ signedIn: true, syncEnabled: false, state: "local_only", avatarSeed: "u1" })
    const button = screen.getByRole("button")
    expect(button.className).toContain("opacity-50")
    expect(screen.getByTestId("cloud-state-dot")).toBeInTheDocument()
  })

  it("does not mute an account that is actively syncing", () => {
    renderWith({ signedIn: true, syncEnabled: true, state: "synced", avatarSeed: "u1" })
    expect(screen.getByRole("button").className).not.toContain("opacity-50")
  })

  it("offers the account menu when signed in", async () => {
    renderWith({ signedIn: true, syncEnabled: true, state: "synced", username: "ragnar-athena" })
    await userEvent.click(screen.getByRole("button"))
    const texts = state.itemsCreated.map((i) => i.text)
    expect(texts).toContain("Account settings")
    expect(texts).toContain("View public profile")
    expect(texts).toContain("Sync now")
    expect(texts).toContain("Sign out")
  })

  it("always offers Account settings, even before a username exists", async () => {
    // /account is where the picture and visibility are changed, and it is
    // reachable from the account id alone — unlike the public profile, whose URL
    // needs a username. Without this the feature is unreachable from the app.
    renderWith({ signedIn: true, syncEnabled: true, username: null })
    await userEvent.click(screen.getByRole("button"))
    expect(state.itemsCreated.map((i) => i.text)).toContain("Account settings")
  })

  it("disables Sync now when uploading is switched off", async () => {
    renderWith({ signedIn: true, syncEnabled: false, state: "local_only" })
    await userEvent.click(screen.getByRole("button"))
    expect(state.itemsCreated.find((i) => i.text === "Sync now")?.enabled).toBe(false)
  })

  it("disables Sync now for an account that is not enabled", async () => {
    // It would fail with a 403 every time; an item that silently does nothing
    // is worse than a disabled one.
    renderWith({ signedIn: true, syncEnabled: true, state: "cloud_access_not_enabled" })
    await userEvent.click(screen.getByRole("button"))
    expect(state.itemsCreated.find((i) => i.text === "Sync now")?.enabled).toBe(false)
  })

  it("omits the profile link for an account with no username yet", async () => {
    renderWith({ signedIn: true, syncEnabled: true, username: null })
    await userEvent.click(screen.getByRole("button"))
    expect(state.itemsCreated.map((i) => i.text)).not.toContain("View public profile")
  })
})
