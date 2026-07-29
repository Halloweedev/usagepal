import { useState } from "react"
import { GithubLogo } from "@phosphor-icons/react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { StepShell } from "@/components/onboarding/step-shell"
import { PixelAvatar } from "@/components/pixel-avatar"

/**
 * The cloud opt-in step (spec §7.1).
 *
 * The sharing checkbox is **on by default and visible on the same screen as the
 * sign-in button**. That co-location is what keeps "never enabled silently"
 * true, so it must not move behind a disclosure.
 *
 * "Continue without an account" with the box ticked creates an anonymous cloud
 * account; with it unticked the app stays entirely local and no account is
 * created at all.
 */

type CloudStepProps = {
  /** Sign in with GitHub. Opens the system browser. */
  onSignIn: (share: boolean) => void
  /** Continue without signing in. `share` decides whether an account is made. */
  onSkip: (share: boolean) => void
  busy: boolean
  /** Orchestrator-provided Back button, rendered left of the primary action. */
  backButton?: React.ReactNode
}

/** Fixed seeds, so the preview mosaics are stable rather than changing per render. */
const PREVIEW_SEEDS = ["ragnar-athena", "bjorn-freya", "apollo-odysseus"]

export function CloudStep({ onSignIn, onSkip, busy, backButton }: CloudStepProps) {
  // ON by default, per §7.1 and the "Cloud sync default: On" decision.
  const [share, setShare] = useState(true)

  return (
    <StepShell
      title="Sign in to UsagePal"
      description="Track your rank and keep your history backed up."
      actions={
        <>
          {backButton}
          <Button size="sm" onClick={() => onSignIn(share)} disabled={busy}>
            <GithubLogo className="size-4" aria-hidden />
            Sign in with GitHub
          </Button>
        </>
      }
    >
      <div className="mx-auto w-full max-w-sm space-y-4">
        <div className="flex items-center justify-center gap-2" aria-hidden>
          {PREVIEW_SEEDS.map((seed) => (
            <PixelAvatar key={seed} seed={seed} size={36} />
          ))}
        </div>

        <div className="rounded-2xl border bg-card p-2 shadow-sm">
          <label className="flex items-start gap-3 rounded-xl px-4 py-3 transition-colors hover:bg-muted/60 select-none">
            <Checkbox
              className="mt-0.5"
              checked={share}
              onCheckedChange={(checked) => setShare(checked === true)}
              aria-label="Share my usage on the leaderboard"
            />
            <span className="text-sm">
              <span className="font-medium text-foreground">
                Share my usage on the leaderboard
              </span>
              <span className="block text-xs text-muted-foreground">
                Your username and token counts will be public. Change this anytime
                in Settings.
              </span>
            </span>
          </label>
        </div>

        <button
          type="button"
          onClick={() => onSkip(share)}
          disabled={busy}
          className="mx-auto block text-sm text-muted-foreground underline-offset-4 hover:underline disabled:opacity-50"
        >
          Continue without an account
        </button>
      </div>
    </StepShell>
  )
}
