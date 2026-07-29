import { beforeEach, describe, expect, it, vi } from "vitest"
import type { CloudStatus } from "@/bindings"

const { commandsMock } = vi.hoisted(() => ({
  commandsMock: {
    cloudStatus: vi.fn(),
    cloudSignIn: vi.fn(),
    cloudSignOut: vi.fn(),
    cloudSetSyncEnabled: vi.fn(),
    cloudSyncNow: vi.fn(),
    cloudCreateAnonymous: vi.fn(),
  },
}))

vi.mock("@/bindings", () => ({
  commands: commandsMock,
  events: { cloudStatus: { listen: vi.fn() } },
}))

import { INITIAL_STATUS, isCloudActive, useAppCloudStore } from "@/stores/app-cloud-store"

const status = (overrides: Partial<CloudStatus> = {}): CloudStatus => ({
  ...INITIAL_STATUS,
  ...overrides,
})

describe("app cloud store", () => {
  beforeEach(() => {
    Object.values(commandsMock).forEach((fn) => fn.mockReset())
    commandsMock.cloudStatus.mockResolvedValue(INITIAL_STATUS)
    commandsMock.cloudSignIn.mockResolvedValue({ status: "ok", data: null })
    commandsMock.cloudSignOut.mockResolvedValue({ status: "ok", data: null })
    commandsMock.cloudSetSyncEnabled.mockResolvedValue({ status: "ok", data: null })
    commandsMock.cloudSyncNow.mockResolvedValue({ status: "ok", data: null })
    commandsMock.cloudCreateAnonymous.mockResolvedValue({ status: "ok", data: null })
    useAppCloudStore.getState().resetState()
  })

  it("never exposes anything token-shaped", () => {
    // The IPC boundary rule, asserted on the front-end side as well as in Rust.
    // If a credential ever reaches this store, it reaches the webview.
    useAppCloudStore.getState().applyStatus(status({ signedIn: true, username: "ragnar-athena" }))
    const serialised = JSON.stringify(useAppCloudStore.getState()).toLowerCase()
    for (const forbidden of ["token", "secret", "bearer", "password"]) {
      expect(serialised).not.toContain(forbidden)
    }
  })

  it("starts local-only and unhydrated", () => {
    expect(useAppCloudStore.getState().status).toEqual(INITIAL_STATUS)
    expect(useAppCloudStore.getState().hydrated).toBe(false)
    expect(useAppCloudStore.getState().status.signedIn).toBe(false)
  })

  it("assumes a private account until told otherwise", () => {
    // Erring the other way would render someone as public before /api/me has
    // confirmed anything.
    expect(INITIAL_STATUS.isPrivate).toBe(true)
  })

  it("hydrates from the command", async () => {
    commandsMock.cloudStatus.mockResolvedValue(status({ signedIn: true, state: "synced" }))
    await useAppCloudStore.getState().hydrate()
    expect(useAppCloudStore.getState().status.state).toBe("synced")
    expect(useAppCloudStore.getState().hydrated).toBe(true)
  })

  it("hydrates only once", async () => {
    await useAppCloudStore.getState().hydrate()
    await useAppCloudStore.getState().hydrate()
    expect(commandsMock.cloudStatus).toHaveBeenCalledTimes(1)
  })

  it("survives a failed status read rather than blocking startup", async () => {
    commandsMock.cloudStatus.mockRejectedValue(new Error("no ipc"))
    await useAppCloudStore.getState().hydrate()
    expect(useAppCloudStore.getState().hydrated).toBe(true)
    expect(useAppCloudStore.getState().status).toEqual(INITIAL_STATUS)
  })

  it("keeps a refused account signed in", () => {
    // Spec §6.5: "Cloud access not enabled" is NOT a sign-in prompt. Signing in
    // again cannot enable an account, so offering it would send the user round
    // a loop that never terminates.
    useAppCloudStore
      .getState()
      .applyStatus(status({ state: "cloud_access_not_enabled", signedIn: true, username: "ragnar-athena" }))
    const { status: current } = useAppCloudStore.getState()
    expect(current.signedIn).toBe(true)
    expect(current.state).toBe("cloud_access_not_enabled")
  })

  it("reflects the toggle immediately, before the command resolves", async () => {
    let release: (value: unknown) => void = () => {}
    commandsMock.cloudSetSyncEnabled.mockReturnValue(new Promise((r) => (release = r)))
    const pending = useAppCloudStore.getState().setSyncEnabled(true)
    expect(useAppCloudStore.getState().status.syncEnabled).toBe(true)
    release({ status: "ok", data: null })
    await pending
  })

  it("passes the requested sync setting through", async () => {
    await useAppCloudStore.getState().setSyncEnabled(false)
    expect(commandsMock.cloudSetSyncEnabled).toHaveBeenCalledWith(false)
  })

  it("counts an account as active only when signed in and switched on", () => {
    expect(isCloudActive(status({ signedIn: true, syncEnabled: true, state: "synced" }))).toBe(true)
    expect(isCloudActive(status({ signedIn: true, syncEnabled: false, state: "local_only" }))).toBe(false)
    expect(isCloudActive(status({ signedIn: false, syncEnabled: true, state: "sign_in_required" }))).toBe(false)
    // A refused account is signed in and switched on, but nothing is going
    // anywhere — the sidebar dot must not read as healthy.
    expect(
      isCloudActive(status({ signedIn: true, syncEnabled: true, state: "cloud_access_not_enabled" })),
    ).toBe(false)
  })

  it("still counts offline and failed as active", () => {
    // These are transient. Showing them as inactive would make a flaky network
    // look like the user had been signed out.
    expect(isCloudActive(status({ signedIn: true, syncEnabled: true, state: "offline" }))).toBe(true)
    expect(isCloudActive(status({ signedIn: true, syncEnabled: true, state: "sync_failed" }))).toBe(true)
  })
})

describe("app cloud store — malformed input", () => {
  beforeEach(() => {
    Object.values(commandsMock).forEach((fn) => fn.mockReset())
    useAppCloudStore.getState().resetState()
  })

  it("keeps the last good status when the command returns nothing", async () => {
    // `commands.cloudStatus()` resolves to undefined when the invoke layer is
    // unavailable. Storing that crashes every consumer on the next render.
    commandsMock.cloudStatus.mockResolvedValue(undefined)
    await useAppCloudStore.getState().hydrate()
    expect(useAppCloudStore.getState().status).toEqual(INITIAL_STATUS)
    expect(useAppCloudStore.getState().status.displayName).toBeNull()
  })

  it("ignores a malformed status event", () => {
    useAppCloudStore.getState().applyStatus(undefined as unknown as CloudStatus)
    expect(useAppCloudStore.getState().status).toEqual(INITIAL_STATUS)
    useAppCloudStore.getState().applyStatus({} as CloudStatus)
    expect(useAppCloudStore.getState().status).toEqual(INITIAL_STATUS)
  })
})
