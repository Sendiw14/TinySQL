# Motion

Rules: [ADR-11](../decisions/ADR-11-brand-tokens-motion.md). This lists what is built. Everything is plain CSS.

| Element | Where | Starts when | What changes | Time |
|---|---|---|---|---|
| Bars under the query | `/` | The page loads, once | Each bar grows to the width of its token. The text is there from the start | 450 ms |
| Steps of an explanation | `/`, `/architecture`, `/docs/transactions` | The reader chooses a step | Opacity. On a phone the steps change at once | 250 ms |
| Links and buttons | Website and Studio | Pointer or press | Color of text, background and border | 120 ms |

With `prefers-reduced-motion: reduce`, or with the setting in Studio, nothing moves and the final state shows at once. One rule in `packages/ui/src/theme.css` does this for both apps. Test: "reduced motion stops all animation".

Left out from the first plan: movement of headlines and sections while scrolling, drawn tree splits, sliding menus and the Motion library. The page explains the same without them.
