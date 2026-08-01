/**
 * The two web addresses the app sends people to, in one place.
 *
 * Both the account button on the rail and Settings → Cloud offer these, and a
 * second copy of a hostname is how one surface ends up pointing at a page that
 * has moved. Same reasoning as @/lib/cloud-state-tone.
 */

/**
 * Account settings live on the website, not in the app: changing your picture
 * needs an upload, a public/private toggle and a confirmation step, and the
 * picture is a property of the public profile. The app links out rather than
 * duplicating that surface.
 */
export const ACCOUNT_URL = "https://usagepal.com/account"

/** A public profile, by username. Append the username. */
export const PROFILE_BASE = "https://usagepal.com/u/"

export function profileUrl(username: string): string {
  return `${PROFILE_BASE}${username}`
}
