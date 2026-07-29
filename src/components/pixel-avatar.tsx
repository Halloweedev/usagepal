import { useMemo } from "react"
import { pixelAvatarDataUri } from "@/lib/avatar/pixel-avatar"
import { cn } from "@/lib/utils"

/**
 * The account avatar, in priority order (spec §7.3):
 *
 *   1. the GitHub image, if the account has one
 *   2. the generated pixel avatar, seeded by account id
 *
 * `src` is always a `data:` URI, never a remote URL — Rust downloads the GitHub
 * image and hands it over encoded, because the app's CSP is
 * `img-src 'self' data: blob:` and an `https://` source would silently fail to
 * render. That also means the avatar survives going offline.
 *
 * The generated fallback is the privacy-safe default and matters more than it
 * looks: the server blanks `image` for private profiles, so a private user falls
 * back to a mosaic that is recognisably theirs rather than a blank silhouette.
 */
export function PixelAvatar({
  src,
  seed,
  size = 24,
  className,
  alt = "",
}: {
  /** A `data:` URI for the GitHub image, when there is one. */
  src?: string | null
  /** Account id. Never the username — that would change on a rename. */
  seed?: string | null
  size?: number
  className?: string
  alt?: string
}) {
  // Keyed on the seed alone: regenerating the mosaic on every status event
  // would rebuild an identical string several times a minute while syncing.
  const generated = useMemo(() => (seed ? pixelAvatarDataUri(seed) : null), [seed])

  const resolved = src ?? generated

  if (!resolved) {
    // Neither a photo nor a seed — the signed-out case. A muted circle rather
    // than a broken image.
    return (
      <span
        data-testid="pixel-avatar-placeholder"
        aria-hidden
        className={cn("inline-block rounded-full bg-muted", className)}
        style={{ width: size, height: size }}
      />
    )
  }

  return (
    <img
      data-testid={src ? "account-photo" : "pixel-avatar"}
      src={resolved}
      alt={alt}
      width={size}
      height={size}
      className={cn("rounded-full object-cover", className)}
      // Rendering is pure and local; nothing here should ever hit the network.
      draggable={false}
    />
  )
}
