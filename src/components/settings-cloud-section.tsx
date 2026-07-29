import { useEffect } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import type { CloudConnection, CloudStatus } from "@/bindings"
import { useAppCloudStore } from "@/stores/app-cloud-store"

/**
 * Settings → Cloud (spec §7.4).
 *
 * Its own component rather than more of `settings.tsx`, which is already 867
 * lines and over the ~500 LOC guideline in AGENTS.md.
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
 * Dot colour per state. Red is reserved for genuine failure — a refused account
 * and a missing sign-in are neither errors nor successes, so they are amber.
 */
const STATE_TONE: Record<CloudConnection, string> = {
  local_only: "bg-muted-foreground",
  cloud_on: "bg-primary",
  syncing: "bg-primary animate-pulse",
  synced: "bg-primary",
  offline: "bg-amber-500",
  sync_failed: "bg-destructive",
  sign_in_required: "bg-amber-500",
  cloud_access_not_enabled: "bg-amber-500",
}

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

  return (
    <section>
      <h3 className="text-lg font-semibold mb-0">Cloud</h3>
      <p className="text-sm text-muted-foreground mb-2">
        Keep your history and track your rank
      </p>

      <div className="rounded-lg border bg-card p-3 space-y-3">
        <div className="flex items-center gap-2">
          <span
            aria-hidden
            className={`size-2 rounded-full shrink-0 ${STATE_TONE[status.state]}`}
          />
          <span className="text-sm font-medium text-foreground">
            {STATE_LABEL[status.state]}
          </span>
          {name && (
            <span className="ml-auto text-sm text-muted-foreground truncate">{name}</span>
          )}
        </div>

        {status.message && (
          <p className="text-xs text-muted-foreground">{status.message}</p>
        )}

        <label className="flex items-start gap-2 text-sm select-none text-foreground">
          <Checkbox
            key={`cloud-sync-${status.syncEnabled}`}
            checked={status.syncEnabled}
            onCheckedChange={(checked) => void setSyncEnabled(checked === true)}
            aria-label="Share my usage on the leaderboard"
          />
          <span>
            Share my usage on the leaderboard
            <span className="block text-xs text-muted-foreground">
              Your username and token counts will be public. Turning this off stops
              future uploads — nothing is deleted.
            </span>
          </span>
        </label>

        {status.signedIn && (
          <p className="text-xs text-muted-foreground">
            Last synced: {formatLastSync(status.lastSyncAt)}
          </p>
        )}

        <div className="flex gap-2">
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

        {status.signedIn && (
          <p className="text-xs text-muted-foreground">
            {/* Two different places on purpose: /account is where you change your
                picture and visibility, /u/<name> is what everyone else sees. */}
            Change your picture and visibility at usagepal.app/account
            {status.username && <> · your public profile is usagepal.app/u/{status.username}</>}
          </p>
        )}
      </div>
    </section>
  )
}
