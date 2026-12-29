"use client";

import { buttonClass } from "@tinysql/ui";
import { type ReactNode, useState } from "react";

/** Steps the reader controls. All of them are in the page, so nothing depends on JavaScript or motion. */
export function Stepper({
  label,
  steps,
  head,
}: {
  label: string;
  steps: { name: string; body: ReactNode }[];
  head?: (active: number) => ReactNode;
}) {
  const [active, setActive] = useState(0);
  const last = steps.length - 1;
  return (
    <section aria-label={label}>
      {head?.(active)}
      <div className="step-controls mb-6 flex flex-wrap items-center gap-x-6 gap-y-3 border-b border-hairline">
        <ol className="flex flex-wrap gap-x-5">
          {steps.map((step, i) => (
            <li key={step.name}>
              <button
                type="button"
                aria-current={i === active ? "step" : undefined}
                onClick={() => setActive(i)}
                className={`-mb-px min-h-11 border-b-2 text-sm font-medium ${
                  i === active ? "border-accent text-accent" : "border-transparent text-ink-2 hover:text-ink"
                }`}
              >
                {i + 1}. {step.name}
              </button>
            </li>
          ))}
        </ol>
      </div>
      <ol className="steps">
        {steps.map((step, i) => (
          <li key={step.name} data-active={i === active}>
            <h3 className="sr-only">
              Step {i + 1}: {step.name}
            </h3>
            {step.body}
          </li>
        ))}
      </ol>
      <div className="step-controls mt-6 flex items-center gap-3">
        <button
          type="button"
          disabled={active === 0}
          onClick={() => setActive(active - 1)}
          className={buttonClass()}
        >
          Previous
        </button>
        <button
          type="button"
          disabled={active === last}
          onClick={() => setActive(active + 1)}
          className={buttonClass()}
        >
          Next
        </button>
        <p role="status" className="text-sm text-ink-2">
          Step {active + 1} of {steps.length}
          <span className="sr-only">: {steps[active]?.name}</span>
        </p>
      </div>
    </section>
  );
}
