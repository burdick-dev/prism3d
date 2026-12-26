# Check tokens and shared components against Figma, and review visual changes without baselines

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-25

## Context and Problem Statement

How do we keep the built workshop true to the design file, and notice a visual change nobody intended?

Nothing checks appearance today. Element tests run in happy-dom, which has no layout, and no Playwright suite compares how a screen looks. [`foundation-tokens.css`](../../shared/web/foundation-tokens.css) and [tokens.md](../design/tokens.md) are copied from the Foundations page by hand. The colors and type still match, but the stylesheet has gained tokens the design file does not define, and spacing and radius have no tokens at all.

## Decision Drivers

- The design file is the source of truth for the style guide and the shared components. It does not need pixel parity with the build.
- A check must not depend on the content of a screen. A frame drawn with sample data and a screen rendered from test data differ for reasons that are not defects.
- No baseline images to store, approve or maintain.
- The design leads the code and keeps frames for features that are not built. A design that has moved ahead must not fail an unrelated pull request.
- A pull request job receives no secret, writes nothing and never contacts an outside service ([writing workflows](../development/ci.md#writing-workflows)).
- Existing code does not meet the rules yet. New work must, while the rest is fixed.

## Considered Options

- Keep copying by hand and rely on review.
- Stored screenshot baselines, committed or held by a hosted service.
- Pixel comparison of built screens against Figma frames.
- A component catalogue with a design link beside each story.
- Compare properties against a committed Figma export, and review a main-versus-branch render.

## Decision Outcome

Chosen option: "Compare properties against a committed Figma export, and review a main-versus-branch render", because it makes the design file the source without tying a check to content or to stored images.

**The export.** A thread with Figma access exports two files and commits them: the tokens (the Color collection in both modes, the text styles, and the spacing and radius scales) in the design-tokens JSON format, and a component spec. Prototype collections such as sample readings are not exported. Checks read the committed files and never contact Figma. A design change reaches the code as a pull request that updates the export and makes the code agree.

**Tokens.** Color, type, spacing and radius are Figma variables and text styles. `foundation-tokens.css` and the tables in `tokens.md` are generated from the token export by [tooling](../development/ci.md#tooling-languages), and a generated file that differs from the export fails. Element styles use the tokens. A raw color, type, spacing or radius value in an element style fails.

**Shared components.** The component spec holds, for each shared component and variant, its fills and strokes by variable, text styles, padding, gap, radius and fixed sizes. A mapping pairs each one with a [Lit element](0008-frontend-composition.md#the-element-contract) and the attributes or properties that put it in that state. A Playwright suite mounts each mapped element in each state and compares its computed styles with the spec:

- Colors and type must come from the same token. Two tokens can share a value, as `--danger` and `--status-failed` do, so the suite gives every token a distinct value while it compares.
- Spacing and radius must match exactly.
- A fixed size may differ by a pixel or two.
- A size that hugs or fills is not compared.

A difference fails. A Figma component with no mapped element, or an element with no Figma component, is reported and does not fail. Whole screens are not compared with their frames; the [design mandates](../design/README.md) and behavior tests cover them.

**What exists.** Each rule enters the [ratchet](../development/ci.md#ratchet) with the deviations present when it is introduced. After that an entry may only go down, and a fixed deviation must leave the budget.

**Visual changes.** For a pull request that changes web code, one job renders the same seeded screens and component states from `origin/main` and from the pull request, in the same container. Camera feeds, animation and clocks are frozen or masked. It records images and, for mapped elements, computed styles and positions, so a change reads as "card padding 12 → 16". The renders from main are a cache keyed by commit, not a baseline: nothing is committed or approved. The job fails only when it cannot produce the report, never because the screens differ.

**The reviewer.** A review bot reads that report apart from the pull request's jobs, as CodeRabbit and Repowise do. Rules sort each change:

- Explained by Figma: the pull request's export diff says the same thing.
- Explained by code: the pull request changed a file the element is built from.
- Unexplained: neither.

A vision-capable model reads the code-explained changes with the code diff, the description and the linked issue. It summarises each and says whether it matches the issue or looks like a side effect. The model provider is configurable. The bot posts one comment, updated on each push, and its own check:

| Verdict | When |
| --- | --- |
| Pass | Nothing changed, or every change is explained by Figma |
| Neutral | Changes are explained by code and consistent with the issue |
| Fail | A change is unexplained, contradicts Figma, or looks like a side effect the issue did not ask for |

The check is not required. The model advises: it cannot turn a fail from the rules into a pass, and the rules give a verdict when the model is unavailable.

### Consequences

- Good, because a token cannot drift from the design file, and the stylesheet cannot gain a token the file lacks.
- Good, because a failure names a component, a property and two values.
- Good, because an intended visual change needs no approval step and leaves no image behind.
- Bad, because the property checks only cover what the design file defines with variables and auto layout. The shared library has to be kept in that form.
- Bad, because nothing proves that a whole screen matches its frame.
- Bad, because the render job builds and renders main as well as the pull request.
- Bad, because the verdict on a code-explained change depends on a model, so it is advice and not a gate.

### Confirmation

- Editing a generated token file by hand, or changing the export without regenerating, fails.
- A new raw value in an element style fails, and so does a ratchet entry that could be lower.
- Changing a mapped element's padding, color or type away from its spec fails with the component, property and both values.
- No check contacts Figma, and the repository holds no rendered image of a screen.
- A pull request that changes an element's style gets a report and a verdict, and a failing verdict does not block the merge.

## Pros and Cons of the Options

### Copy by hand

- Good, because it needs nothing new.
- Bad, because the stylesheet has already gained eleven tokens the design file does not define, and nothing notices.

### Stored screenshot baselines

- Good, because any visual change is caught.
- Bad, because the baseline is yesterday's build, not the design.
- Bad, because images have to be stored and every intended change approved. A hosted service moves the storage and keeps the approvals.

### Pixel comparison against Figma frames

- Good, because the design is the baseline.
- Bad, because each compared frame must be drawn with the same content as the test data and kept that way.

### A component catalogue

- Good, because a person can look at the component beside its design.
- Bad, because it is a second harness beside the element tests, and it shows a difference without checking one.

### Committed export and a main-versus-branch render

- Good, because the comparison is independent of content and needs no stored image.
- Bad, because it is ours to build: the export, the generator, the component check, the render job and the bot.

## More Information

[#877](https://github.com/prism3d-app/prism3d/issues/877) tracks the work. Related: [ADR 0005](0005-testing-trophy.md) for where a test belongs and [ADR 0008](0008-frontend-composition.md) for the element contract.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
