import type { CloudConnection } from "@/bindings"

/**
 * The colour of the cloud state dot, in one place.
 *
 * ## Why healthy is green and not `bg-primary`
 *
 * It was `bg-primary`, which is not a status colour at all: in the light theme
 * `--primary` is oklch(0.21 …), the near-black used for body text and filled
 * buttons, so "signed in and syncing" drew a BLACK dot on the account avatar —
 * indistinguishable from ordinary chrome, and reading as off rather than well.
 * In dark it inverts to #ededed and goes white, so the one state meaning
 * "everything is fine" had no stable colour of its own.
 *
 * `--green-500` is the token for this. It is already theme-aware — stock
 * Tailwind green in light, the lime derived from the page accent in dark — so
 * the dot stays a status colour on both.
 *
 * ## Why this file exists
 *
 * The map used to be copy-pasted into account-menu.tsx and
 * settings-cloud-section.tsx, the first of them carrying the comment "Matches
 * Settings → Cloud so the two never disagree". Two literals cannot promise
 * that; one export can.
 *
 * The scale is deliberate: muted for off, green for working, amber for the
 * states that are neither wrong nor finished, destructive for failure.
 */
export const CLOUD_STATE_TONE: Record<CloudConnection, string> = {
  local_only: "bg-muted-foreground",
  cloud_on: "bg-green-500",
  syncing: "bg-green-500 animate-pulse",
  synced: "bg-green-500",
  offline: "bg-amber-500",
  sync_failed: "bg-destructive",
  sign_in_required: "bg-amber-500",
  cloud_access_not_enabled: "bg-amber-500",
}
