import { create } from "zustand"
import { commands, events, type CloudStatus, type CloudConnection } from "@/bindings"

/**
 * Mirror of the cloud state Rust owns.
 *
 * This store holds NO cloud logic of its own — it calls commands and reflects
 * the `cloud:status` event. Every decision (which of the eight states applies,
 * whether a failure costs the credential) is made in Rust, because that is where
 * the token is and where the rules are tested.
 *
 * There is deliberately no token here, and there is nothing to add one from:
 * `CloudStatus` has no such field.
 */

/** Before the first status arrives, the app is local-only as far as anyone knows. */
export const INITIAL_STATUS: CloudStatus = {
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

/** States in which the app is uploading, or would be if it could. */
const ACTIVE: CloudConnection[] = ["cloud_on", "syncing", "synced", "offline", "sync_failed"]

/**
 * Whether a value from the IPC boundary is actually a status.
 *
 * Not paranoia about Rust: `commands.cloudStatus()` resolves to `undefined` if
 * the invoke layer is unavailable or returns nothing, and storing that would
 * crash every consumer on the next render with an unreadable
 * "cannot read properties of undefined". A malformed status is dropped and the
 * last good one kept, which degrades to "the UI is slightly stale" instead.
 */
function isCloudStatus(value: unknown): value is CloudStatus {
  return typeof value === "object" && value !== null && typeof (value as CloudStatus).state === "string"
}

type AppCloudStore = {
  status: CloudStatus
  hydrated: boolean
  /** Set when the last sign-in absorbed an anonymous account (spec §4.3). */
  claimed: boolean
  hydrate: () => Promise<void>
  applyStatus: (status: CloudStatus) => void
  signIn: () => Promise<void>
  signOut: () => Promise<void>
  setSyncEnabled: (enabled: boolean) => Promise<void>
  syncNow: () => Promise<void>
  createAnonymous: () => Promise<void>
  acknowledgeClaim: () => void
  resetState: () => void
}

const initialState = {
  status: INITIAL_STATUS,
  hydrated: false,
  claimed: false,
}

export const useAppCloudStore = create<AppCloudStore>((set, get) => ({
  ...initialState,

  hydrate: async () => {
    if (get().hydrated) return
    try {
      const status = await commands.cloudStatus()
      set(isCloudStatus(status) ? { status, hydrated: true } : { hydrated: true })
    } catch (error) {
      console.error("Failed to read cloud status:", error)
      set({ hydrated: true })
    }
  },

  applyStatus: (status) => {
    if (isCloudStatus(status)) set({ status })
  },

  signIn: async () => {
    // Opens the system browser and returns immediately. The sign-in completes
    // through the deep-link callback, which Rust handles and reports as a
    // status change — there is nothing to await here.
    const result = await commands.cloudSignIn()
    if (result.status === "error") console.error("Sign-in failed to start:", result.error)
  },

  signOut: async () => {
    const result = await commands.cloudSignOut()
    if (result.status === "error") console.error("Sign-out failed:", result.error)
  },

  setSyncEnabled: async (enabled) => {
    // Optimistic so the toggle does not lag behind the tap; the event that
    // follows is authoritative and will correct it if the write failed.
    set({ status: { ...get().status, syncEnabled: enabled } })
    const result = await commands.cloudSetSyncEnabled(enabled)
    if (result.status === "error") console.error("Failed to change cloud sync:", result.error)
  },

  syncNow: async () => {
    const result = await commands.cloudSyncNow()
    if (result.status === "error") console.error("Sync failed to start:", result.error)
  },

  createAnonymous: async () => {
    const result = await commands.cloudCreateAnonymous()
    if (result.status === "error") console.error("Failed to create an account:", result.error)
  },

  acknowledgeClaim: () => set({ claimed: false }),

  resetState: () => set({ ...initialState }),
}))

/** True when the account is signed in and uploading is switched on. */
export function isCloudActive(status: CloudStatus): boolean {
  return status.signedIn && status.syncEnabled && ACTIVE.includes(status.state)
}

/**
 * Subscribe to Rust's status events. Call once at app start.
 *
 * Returns the unlisten function.
 */
export async function listenForCloudStatus(): Promise<() => void> {
  const unlistenStatus = await events.cloudStatus.listen((event) => {
    useAppCloudStore.getState().applyStatus(event.payload)
  })
  return () => {
    unlistenStatus()
  }
}
