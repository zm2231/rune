# rune-kit

Generic, themable components for Rune matching the names, variants, sizes, and states of
`@opencode/ui`. Components read only semantic tokens from a `Kit`; nothing in this crate is
OpenCode-specific.

Try every component live in your browser at [anoma.ly/rune/components/](https://anoma.ly/rune/components/) (compiled from `examples/kit-gallery` to WebAssembly), or browse locally with `cargo run -p kit-gallery -- --explorer`.

![gallery, light](../../demo/kit/index-light.png) ![gallery, dark](../../demo/kit/index-dark.png)

## The split (PLAN.md §7)

| Crate | Holds | Brand-specific? |
|---|---|---|
| `crates/rune` | Elements, layout, renderer, `Theme::from_json`, box shadows, gradients, `El::anchored` overlays. | No |
| `crates/rune-kit` | `Kit` token schema (`Palette`, `Elevation`, `Type`, `Radius`, `Motion`, `Glyphs`, `Metrics`), components, and `Kit::neutral`. | No |
| `themes/opencode` (`rune-theme-opencode`) | OpenCode's resolved light/dark theme tokens (`assets/theme.json`), fonts, icons, and `Kit` mapping. | Yes (only here) |
| `examples/kit-gallery` | One scene per story ID (`--kit neutral` renders on `Kit::neutral`). | Uses the theme |

## Quick start

```rust
// App state holds `theme: KitTheme`, made once with `rune_theme_opencode::kit_theme()`.
cx.with_kit(&s.theme, |cx| {
let k = &*cx.kit(); // this window's kit: appearance, blend mode, contrast
let mut layer = Vec::new(); // anchored overlays mounted above the body
let body = col()
    .child(Button::new("Save").variant(ButtonVariant::Contrast).on_press(|s: &mut App| s.save()).build(k))
    .child(Switch::new(s.sync).label("Sync").on_toggle(|s: &mut App| s.sync = !s.sync).build(k))
    .child(
        Select::new("model", &MODELS)
            .current(Some(&s.model))
            .open(s.open == Some("model"))
            .on_toggle(|s: &mut App| s.toggle("model"))
            .on_close(|s: &mut App| s.open = None)
            .on_choose(|s: &mut App, v: &str, _: &mut Tx| s.model = v.into())
            .build(k, &mut layer),
    );
rune_kit::root(body, layer)
})
```

- **Custom palettes & metrics:** `Kit::from_palette(PaletteSeed { bg, fg, accent })` derives
  accessible semantic tokens in OKLab; `k.metrics` overrides per-component heights, padding, radii,
  flat switch chrome, and `PopupBackdrop::frosted(sigma, alpha)` across menus and popovers.
- **Text contrast:** text the kit derives reads at 4.5:1 (7:1 under Increase Contrast) on
  `bg_base`, `bg_deep` and `layer_01`; colours an app sets afterwards draw as given. End with
  `k.legible_text()` (after `k.increased_contrast()` when the system asks for it) to move the text
  tokens and `k.roles` colours that fall short toward black or white along their hue, and use
  `rune_kit::legible(fg, fill, 4.5)` for one colour on an app's own surface.
- **Conventions:** non-overlay builders end in `.build(&k)`; overlays take `.build(&k, &mut layer)`
  and return their trigger element. Disabled controls drop attached handlers automatically;
  `.state(State::Hover | Pressed | Focus | Disabled)` forces visual story states.
- **Themes at runtime:** a `KitTheme` turns each window's `KitEnv` (appearance, blend mode,
  increased contrast, system accent) into a `Kit` and keeps its four latest. `cx.with_kit(&theme, |cx| ..)`
  scopes it over part of the view and `cx.kit()` reads the innermost (`Kit::neutral` outside any).
  Replace the theme in app state to change the look; memos built under it build again. Closures
  that outlive the view capture a clone of the `Rc<Kit>`.

## Components

See rustdoc on each builder and `examples/kit-gallery` for every option and scene.

- **Controls & indicators:** `Button` (10 variants × 5 `ControlSize`s, optional `.rolling(key)`
  and inline `.shortcut(..)`), `IconButton`, `Switch` (compact, standard, `.flat()`),
  `SegmentedControl` (icons, badges, `.as_tabs()`, `.scrolls(..)`), `Checkbox`, `RadioGroup`/`RadioItem`,
  `Slider`, `RangeSlider`, `ColorPicker`, `TimeField`, `DateTimeField`, `TabStrip` (with `TabGroup` drag reorder
  and tear-out, and titles held at `TabStrip::title_floor` at every text scale, a crowded strip scrolling with each tab as wide as its title needs), `ScrollOverflow` (edge
  chevrons that page a sideways scroll viewport), `LineChart`, `BarChart`, `Badge`, `Keybind`, `Divider`, `Card`, `Accordion`,
  `Collapsible`, `Spinner`, `Loader`, `Progress`, `ProgressCircle`, and `ScrollBarStyle`
  (`.scroll_bar(&k)`, `.scroll_bars_xy(&k)`, `windows` preset, and `row_pitch` with zero view
  commits per scroll frame).
- **Text inputs & forms:** `TextInput` and `TextArea` wrap `rune::TextEdit` (single-line,
  auto-growing, or scrolling; rich `Mark`s, `Mark::Pill` chips, line fills, `.plain()` composer
  mode, `.read_only(true)`, and `on_change` / `on_submit` / `on_blur` hooks; see
  [`crates/rune-kit/examples/rich_editor.rs`](examples/rich_editor.rs)). Wrap inputs or `Select` in `Field` for a
  visible label and wrapped `.prefix()` / `.suffix()` help or validation text (passing `.label(..)`
  on the inner editor for screen readers; prefer `Field` + `TextInput` over legacy `TextField`).
- **Overlays & menus:** `Dialog`, `Popover`, `HoverCard` (all 12 Floating UI `Placement`s),
  `Select`, `Combobox` / `PopupList` (virtualized fuzzy-filtered listboxes), `Menu` and
  `context_menu` (checkbox/radio items, nested `on_submenu` WAI-ARIA navigation, viewport-clamped
  scrolling, `Menu::from_popup_menu`), `Tooltip`, and `Toast` / `ToastRegion`.
- **App shell (`rune_kit::shell`):** `SplitView`, `Sidebar` (`SidebarSection`, `SidebarRow` with
  inline rename and spring drag `Reorder`, `Sidebar::virtual_rows`, `SidebarPeek`,
  `SidebarToggle`), `Toolbar`, and full-window `Page` sharing traffic-light insets and drag bands
  (`cargo run -p rune-kit --example shell`).

![rich editor](../../demo/kit/rich-editor.png)
![The shell, light](../../demo/kit/shell-light.png)

- **Tree and Table:** virtualized single-tab-stop controls with state-owned cursors and ARIA
  `tree` / `grid` semantics. `Tree` + `FileTree` collapse single-child folder chains, filter
  ancestors, lazy-load branches, and scroll 50k nodes at ~0.4 ms p50 (`--example tree`). `Table`
  + `TableState` support sticky resizable/reorderable headers (`TableColumn::label` for icon
  headers), sorting, `scroll_bar(true)`, `selectable_cells(true)`, `scroll_wide(true)` with
  sideways arrow keys, `frozen_columns`, and `virtual_columns` across 100k+ rows (`--example table`).
- **Markdown (feature `markdown`):** streaming-friendly CommonMark + GFM tables (`Markdown::new`),
  cross-block `selectable(true)` copy, `markdown::find` byte-range highlights, `MissingImage`
  fallback modes, `diff` fences, 80-language build-time syntax highlighting via `rune_kit::syntax`
  (`rune-highlights`), and 17 native diagram types via `mermaid` fences (feature `mermaid`,
  `rune-mermaid`).
- **Diff (`rune_kit::diff`):** `diff::parse` and `FileDiff::from_texts` feed a virtualized
  `DiffView` supporting unified and split modes (wrapped via `set_wrap(true)` or unwrapped with
  horizontal `scroll_bar(true)`), word-level highlights, syntax colouring, expandable context
  folds, sticky file headers, line-range selection, and inline review annotations
  (`cargo run -p rune-kit --example diff`).

![split diff](../../demo/kit/diff-split-dark.png)

### Accessibility

Every component populates Rune's accessibility tree (see "Accessibility" in
[`crates/rune/README.md`](../rune/README.md)): role, accessible name (visible label, inner text,
or explicit `.label(..)` / `.help(..)` on icon buttons and editors), numeric/choice values,
expanded/checked/selected/modal states, and live regions for errors, badges, and toasts.
`tests/a11y` verifies component trees against goldens in `tests/a11y/golden/` (`RUNE_BLESS=1`
updates them).

## Checking against Storybook

```sh
OPENCODE=<path/to/opencode> scripts/kit-diff.py [--only button,switch] [--schemes light]
```

Renders matching `kit-gallery` scenes and Playwright Storybook stories at 2× into
`perf/kit-diff/<story>/<scheme>/` (`web.png`, `rune.png`, `diff.png`, `side.png`, `report.md`).
Regenerate `themes/opencode` from Storybook with:

```sh
OPENCODE=<path/to/opencode> node themes/opencode/tools/theme.mjs > themes/opencode/assets/theme.json
python3 themes/opencode/tools/icons.py "$OPENCODE/packages/ui/src/icons" > themes/opencode/src/icons.rs
```

Intentional differences vs Linux headless Chromium:

- **Glyph advances & hinting:** Parley retains fractional advances (Chromium on Linux rounds per
  glyph), and `WindfoilChromium` uses quarter-pixel GPU outline box coverage rather than FreeType
  whole-pixel `hintslight`.
- **Motion & chrome:** transitions run on analytic springs (static poses under Reduce Motion);
  textarea resize grips and hover-card trigger underlines are omitted.
