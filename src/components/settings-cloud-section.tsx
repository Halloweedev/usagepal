import { useEffect } from "react"
import { openUrl } from "@tauri-apps/plugin-opener"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import type { CloudConnection, CloudStatus } from "@/bindings"
import { PixelAvatar } from "@/components/pixel-avatar"
import { useAppCloudStore } from "@/stores/app-cloud-store"
import { ACCOUNT_URL, profileUrl } from "@/lib/cloud-links"
import { CLOUD_STATE_TONE } from "@/lib/cloud-state-tone"
import { cn } from "@/lib/utils"

/**
 * Settings → Cloud (spec §7.4).
 *
 * Its own component rather than more of `settings.tsx`, which is already 867
 * lines and over the ~500 LOC guideline in AGENTS.md.
 *
 * ## Why it is built out of the same parts as every other section
 *
 * It used to be a `bg-card` panel with its own border, which no other section
 * on this page uses, so the one section added last was the one that looked
 * bolted on. It now follows the pattern the rest of Settings already had:
 *
 *   - the heading row carries the state, the way Plugins carries its toggle,
 *     which gets the status out of the panel and into the place the eye lands
 *   - controls sit in the `bg-muted/50` tray on `border-border/60` rows, the
 *     same tray the radio groups and the plugin list use
 *   - the two web addresses are `variant="link"` buttons, the way Supporter
 *     links to keylight.dev — they were printed as raw URLs the reader could
 *     not click and had to retype
 *
 * The account row is new and replaces nothing: signing in is the one setting on
 * this page that is about a person rather than a preference, and the avatar is
 * already fetched for the rail.
 */

/** The short label beside the state dot. */
const STATE_LABEL: Record<CloudConnection, string> = {
  local_only: "Not syncing",
  cloud_on: "Cloud on",
  syncing: "Syncing…",
  synced: "Synced",
  offline: "Offline",
  sync_failed: "Sync failed",
  sign_in_required: "Sign-in required",
  cloud_access_not_enabled: "Cloud access not enabled",
}

/**
 * Dot colour lives in @/lib/cloud-state-tone, shared with the account button on
 * the rail. Red is reserved for genuine failure — a refused account and a
 * missing sign-in are neither errors nor successes, so they are amber.
 */

function formatLastSync(at: number | null): string {
  if (at == null) return "Never"
  const date = new Date(at)
  if (Number.isNaN(date.getTime())) return "Never"
  return date.toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  })
}

/**
 * Whether to offer a sign-in button.
 *
 * NOT offered for `cloud_access_not_enabled`: the user is already signed in and
 * signing in again cannot enable an account — only an operator can. Showing the
 * button there sends them round a loop with no exit.
 */
function canSignIn(status: CloudStatus): boolean {
  return !status.signedIn || status.state === "sign_in_required"
}

export function SettingsCloudSection() {
  const status = useAppCloudStore((s) => s.status)
  const hydrate = useAppCloudStore((s) => s.hydrate)
  const signIn = useAppCloudStore((s) => s.signIn)
  const signOut = useAppCloudStore((s) => s.signOut)
  const setSyncEnabled = useAppCloudStore((s) => s.setSyncEnabled)
  const syncNow = useAppCloudStore((s) => s.syncNow)

  useEffect(() => {
    void hydrate()
  }, [hydrate])

  const name = status.displayName ?? status.username
  const username = status.username

  return (
    <section>
      <div className="flex items-center justify-between gap-3">
        <h3 className="text-lg font-semibold mb-0">Cloud</h3>
        <span className="flex min-w-0 items-center gap-1.5 text-sm text-muted-foreground">
          <span
            aria-hidden
            className={cn("size-2 shrink-0 rounded-full", CLOUD_STATE_TONE[status.state])}
          />
          <span className="truncate">{STATE_LABEL[status.state]}</span>
        </span>
      </div>
      <p className="text-sm text-muted-foreground mb-2">
        Keep your history and track your rank
      </p>

      <div className="bg-muted/50 rounded-lg p-1 space-y-1">
        {status.signedIn && (
          <div className="flex items-center gap-2.5 rounded-md border border-border/60 bg-background px-3 py-2">
            <PixelAvatar src={status.avatar} seed={status.avatarSeed} size={26} />
            <span className="min-w-0">
              {name && (
                <span className="block truncate text-sm font-medium text-foreground">{name}</span>
              )}
              <span className="block truncate text-xs text-muted-foreground">
                Last synced: {formatLastSync(status.lastSyncAt)}
              </span>
            </span>
          </div>
        )}

        <div className="rounded-md border border-border/60 bg-background px-3 py-2">
          <label className="flex items-center gap-2 text-sm select-none text-foreground">
            <Checkbox
              key={`cloud-sync-${status.syncEnabled}`}
              checked={status.syncEnabled}
              onCheckedChange={(checked) => void setSyncEnabled(checked === true)}
              aria-label="Share my usage on the leaderboard"
            />
            Share my usage on the leaderboard
          </label>
          <p className="mt-1.5 text-xs text-muted-foreground">
            Your username and token counts will be public. Turning this off stops
            future uploads — nothing is deleted.
          </p>
        </div>

        {status.message && (
          <p className="px-3 py-1 text-xs text-muted-foreground">{status.message}</p>
        )}

        <div className="flex gap-1">
          {canSignIn(status) ? (
            <Button type="button" size="sm" className="flex-1" onClick={() => void signIn()}>
              Sign in with GitHub
            </Button>
          ) : (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="flex-1"
              onClick={() => void syncNow()}
              disabled={status.state === "syncing" || !status.syncEnabled}
            >
              Sync now
            </Button>
          )}
          {status.signedIn && (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="flex-1"
              onClick={() => void signOut()}
            >
              Sign out
            </Button>
          )}
        </div>
      </div>

      {status.signedIn && (
        // Two different places on purpose: /account is where you change your
        // picture and visibility, /u/<name> is what everyone else sees. As
        // buttons rather than printed urls — this is a desktop app, so a url in
        // body text is something the reader has to retype by hand.
        <div className="mt-2 flex flex-wrap items-center gap-x-4">
          <Button
            variant="link"
            className="h-auto p-0 text-xs text-muted-foreground"
            onClick={() => void openUrl(ACCOUNT_URL)}
          >
            Picture and visibility
          </Button>
          {username && (
            <Button
              variant="link"
              className="h-auto p-0 text-xs text-muted-foreground"
              onClick={() => void openUrl(profileUrl(username))}
            >
              Your public profile
            </Button>
          )}
        </div>
      )}
    </section>
  )
}
