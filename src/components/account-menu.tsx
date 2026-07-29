import { useCallback } from "react"
import { UserCircle } from "@phosphor-icons/react"
import { Menu, MenuItem, PredefinedMenuItem } from "@tauri-apps/api/menu"
import { openUrl } from "@tauri-apps/plugin-opener"
import type { CloudConnection, CloudStatus } from "@/bindings"
import { PixelAvatar } from "@/components/pixel-avatar"
import { useAppCloudStore } from "@/stores/app-cloud-store"
import { cn } from "@/lib/utils"

/**
 * The account entry at the foot of the 48px icon rail (spec §7.2), and the menu
 * it opens.
 */

/** Dot colour per state. Matches Settings → Cloud so the two never disagree. */
const DOT_TONE: Record<CloudConnection, string> = {
  local_only: "bg-muted-foreground",
  cloud_on: "bg-primary",
  syncing: "bg-primary animate-pulse",
  synced: "bg-primary",
  offline: "bg-amber-500",
  sync_failed: "bg-destructive",
  sign_in_required: "bg-amber-500",
  cloud_access_not_enabled: "bg-amber-500",
}

const PROFILE_BASE = "https://usagepal.app/u/"
/**
 * Account settings live on the website, not in the app: changing your picture
 * needs an upload, a public/private toggle and a confirmation step, and the
 * picture is a property of the public profile. The app links out rather than
 * duplicating that surface.
 */
const ACCOUNT_URL = "https://usagepal.app/account"

function accountLabel(status: CloudStatus): string {
  // Deliberately not "Sign in to UsagePal". Every button in this app is a
  // UsagePal button, so the product name adds nothing here — and it collides
  // with the About entry when tests query the rail by accessible name.
  if (!status.signedIn) return "Sign in"
  return status.displayName ?? status.username ?? "Your account"
}

export function AccountMenuButton({ className }: { className?: string }) {
  const status = useAppCloudStore((s) => s.status)
  const signIn = useAppCloudStore((s) => s.signIn)
  const signOut = useAppCloudStore((s) => s.signOut)
  const syncNow = useAppCloudStore((s) => s.syncNow)

  const openMenu = useCallback(() => {
    // Not signed in: the button IS the sign-in action. A one-item menu asking
    // the user to click again would be noise.
    if (!status.signedIn) {
      void signIn()
      return
    }

    void (async () => {
      const items = []
      items.push(
        await MenuItem.new({
          id: "account-settings",
          text: "Account settings",
          action: () => {
            void openUrl(ACCOUNT_URL)
          },
        }),
      )
      if (status.username) {
        items.push(
          await MenuItem.new({
            id: "account-profile",
            text: "View public profile",
            action: () => {
              void openUrl(`${PROFILE_BASE}${status.username}`)
            },
          }),
        )
      }
      items.push(
        await MenuItem.new({
          id: "account-sync",
          text: "Sync now",
          // Nothing to sync when uploading is off, and a refused account cannot
          // sync at all — an enabled item that silently does nothing is worse
          // than a disabled one.
          enabled: status.syncEnabled && status.state !== "cloud_access_not_enabled",
          action: () => {
            void syncNow()
          },
        }),
        await PredefinedMenuItem.new({ item: "Separator" }),
        await MenuItem.new({
          id: "account-sign-out",
          text: "Sign out",
          action: () => {
            void signOut()
          },
        }),
      )

      const menu = await Menu.new({ items })
      try {
        await menu.popup()
      } finally {
        await Promise.allSettled([menu.close(), ...items.map((item) => item.close())])
      }
    })().catch(console.error)
  }, [status, signIn, signOut, syncNow])

  // Cloud switched off is shown muted rather than hidden: the account is still
  // there, it is just not uploading.
  const muted = status.signedIn && !status.syncEnabled

  return (
    <button
      type="button"
      onClick={openMenu}
      aria-label={accountLabel(status)}
      title={accountLabel(status)}
      className={cn(
        "relative flex items-center justify-center w-full p-2.5 transition-colors hover:bg-accent",
        muted && "opacity-50",
        className,
      )}
    >
      {status.signedIn ? (
        <PixelAvatar src={status.avatar} seed={status.avatarSeed} size={24} />
      ) : (
        <UserCircle className="size-6 text-muted-foreground" aria-hidden />
      )}

      {status.signedIn && (
        <span
          data-testid="cloud-state-dot"
          aria-hidden
          className={cn(
            "absolute bottom-1.5 right-1.5 size-2 rounded-full ring-2 ring-background",
            DOT_TONE[status.state],
          )}
        />
      )}
    </button>
  )
}
