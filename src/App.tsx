import { useEffect } from "react"
import { MainApp } from "@/components/app/main-app"
import { OnboardingApp } from "@/components/onboarding/onboarding-app"
import { WhatsNewApp } from "@/components/whats-new/whats-new-app"
import { listenForCloudStatus } from "@/stores/app-cloud-store"

/**
 * Subscribe to Rust's `cloud:status` events for the lifetime of this window.
 *
 * WITHOUT THIS THE CLOUD UI IS FROZEN AT WHATEVER IT READ ON LAUNCH. Rust emits
 * on every state change — pairing, sync start and finish, /api/me, any error —
 * but `listenForCloudStatus` had no call site at all, and the store's `hydrate`
 * returns early once `hydrated` is set, so the only read that ever happened was
 * the first one. Signing in through the deep link left Settings → Cloud still
 * showing "Sign in with GitHub" and no Sign out button until the app restarted.
 *
 * Mounted here, above the three window roots, because a window that renders the
 * cloud section is not the only one that needs the state: the onboarding window
 * changes it, and the main window has to see the result.
 */
function useCloudStatusEvents() {
  useEffect(() => {
    let unlisten: (() => void) | null = null
    let cancelled = false

    void listenForCloudStatus().then((fn) => {
      // Unmounted before the listener finished attaching — drop it immediately
      // rather than leaking a subscription onto a dead component.
      if (cancelled) fn()
      else unlisten = fn
    })

    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])
}

function App() {
  useCloudStatusEvents()
  const hash = window.location.hash
  if (hash === "#/setup") return <OnboardingApp />
  if (hash === "#/whats-new") return <WhatsNewApp />
  return <MainApp />
}

export { App }
