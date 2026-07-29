import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { LoginStep } from "@/components/onboarding/steps/login-step"

describe("LoginStep", () => {
  it("defaults the switch to on", () => {
    render(<LoginStep onContinue={() => {}} busy={false} />)
    expect(screen.getByRole("heading", { name: "Start UsagePal on launch" })).toBeInTheDocument()
    expect(screen.getByRole("switch", { name: /Start UsagePal when my Mac starts/ })).toBeChecked()
  })

  it("continues with the switch on", async () => {
    const onContinue = vi.fn()
    render(<LoginStep onContinue={onContinue} busy={false} />)
    await userEvent.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenCalledWith(true)
  })

  it("flips the switch and continues with it off", async () => {
    const onContinue = vi.fn()
    render(<LoginStep onContinue={onContinue} busy={false} />)
    const toggle = screen.getByRole("switch", { name: /Start UsagePal when my Mac starts/ })
    await userEvent.click(toggle)
    expect(toggle).not.toBeChecked()
    await userEvent.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenCalledWith(false)
  })

  it("disables Continue while busy", () => {
    render(<LoginStep onContinue={() => {}} busy={true} />)
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled()
  })

  it("shows the cycling menubar preview and dims it when the switch is off", async () => {
    render(<LoginStep onContinue={() => {}} busy={false} />)
    const preview = screen.getByTestId("menubar-preview")
    expect(preview).toHaveAttribute("data-dimmed", "false")
    await userEvent.click(screen.getByRole("switch", { name: /Start UsagePal when my Mac starts/ }))
    expect(preview).toHaveAttribute("data-dimmed", "true")
  })
})
