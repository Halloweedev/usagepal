import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"

import { CloudStep } from "./cloud-step"

function renderStep(overrides: Partial<Parameters<typeof CloudStep>[0]> = {}) {
  const onSignIn = vi.fn()
  const onSkip = vi.fn()
  render(<CloudStep onSignIn={onSignIn} onSkip={onSkip} busy={false} {...overrides} />)
  return { onSignIn, onSkip }
}

const shareBox = () => screen.getByRole("checkbox", { name: /share my usage/i })
const skipLink = () => screen.getByRole("button", { name: /continue without an account/i })

describe("CloudStep", () => {
  it("has sharing ON by default", () => {
    // Spec §7.1 and the "Cloud sync default: On" decision. The default is the
    // whole reason the checkbox has to be visible on this screen.
    renderStep()
    expect(shareBox()).toBeChecked()
  })

  it("shows the checkbox on the same screen as the sign-in button", () => {
    // Co-location is what keeps "never enabled silently" true. If this ever
    // moves behind a disclosure, the claim stops being true.
    renderStep()
    expect(screen.getByRole("button", { name: /sign in with github/i })).toBeInTheDocument()
    expect(shareBox()).toBeInTheDocument()
  })

  it("states plainly that the username and counts become public", () => {
    // The username cannot be hidden — it IS the profile URL, and the backend
    // documents that as policy. Saying so here is the only honest option.
    renderStep()
    expect(screen.getByText(/will be public/i)).toBeInTheDocument()
  })

  it("says the choice can be changed later", () => {
    renderStep()
    expect(screen.getByText(/change this anytime in settings/i)).toBeInTheDocument()
  })

  it("skipping with sharing left on asks for an account", async () => {
    // "Continue without an account" with the box ticked creates an ANONYMOUS
    // cloud account, claimable later.
    const { onSkip } = renderStep()
    await userEvent.click(skipLink())
    expect(onSkip).toHaveBeenCalledWith(true)
  })

  it("skipping with sharing turned off asks for nothing at all", async () => {
    // The fully-local path. Nothing may be created here.
    const { onSkip } = renderStep()
    await userEvent.click(shareBox())
    expect(shareBox()).not.toBeChecked()
    await userEvent.click(skipLink())
    expect(onSkip).toHaveBeenCalledWith(false)
  })

  it("carries the sharing choice into a GitHub sign-in", async () => {
    const { onSignIn } = renderStep()
    await userEvent.click(shareBox())
    await userEvent.click(screen.getByRole("button", { name: /sign in with github/i }))
    expect(onSignIn).toHaveBeenCalledWith(false)
  })

  it("signs in with sharing on by default", async () => {
    const { onSignIn } = renderStep()
    await userEvent.click(screen.getByRole("button", { name: /sign in with github/i }))
    expect(onSignIn).toHaveBeenCalledWith(true)
  })

  it("blocks both actions while busy", async () => {
    const { onSignIn, onSkip } = renderStep({ busy: true })
    expect(screen.getByRole("button", { name: /sign in with github/i })).toBeDisabled()
    expect(skipLink()).toBeDisabled()
    await userEvent.click(skipLink())
    expect(onSkip).not.toHaveBeenCalled()
    expect(onSignIn).not.toHaveBeenCalled()
  })

  it("renders the back button the orchestrator supplies", () => {
    renderStep({ backButton: <button type="button">Back</button> })
    expect(screen.getByRole("button", { name: "Back" })).toBeInTheDocument()
  })
})
