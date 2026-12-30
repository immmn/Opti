# Brief: the first-run intro of Opti

Opti is a Windows program (Rust + Slint, software renderer, no GPU) that tunes and looks after a PC. After the installer
finishes and Opti starts for the very first time, it plays an intro once. Your job: invent it and make several playable
sketches for the owner to choose from. The owner reads Ukrainian: every visible text in the sketches is Ukrainian.

Everything you write goes into this folder (`docs/design/intro-variants`). Everything else is read-only for you.

## What already exists (read slices, never whole big files)

- `../ui-variants/3d` — Blender scripts of our own 3D PC and notebook: parts, screws, hoses with water, fans, board traces.
  Blender itself: `D:/opti-3d/blender-5.2.6-windows-x64/blender.exe`; helper scripts and renders in `D:/opti-3d`.
- `../../../crates/opti-app/assets/pc` — the baked layers of that model the program draws live (read by
  `crates/opti-app/src/livepc`): each part can be lifted, unscrewed, lit, dyed.
- `../eye-variants` — six painted animated eyes (`eyes.js`); the chosen eye colours the whole program. The brand is an eye.
- `../splash-variants` — the usual launch screen, "from the screen to the PC": the eye wakes on the pump's screen and the
  camera moves away to the whole PC. It plays on every start. The intro must not repeat it, but should end where the
  program's Home begins: the assembled PC standing on the window backdrop.
- `../../live-home-architecture.md` — how the live model works. `../tweaks-variants` — the newest page of the program.

## Rules

- First decide what the intro is made of (our 3D parts, the eyes, the traces of light, something new) and why. Write that
  in `concepts.md` in Ukrainian, plain short sentences: 5–6 ideas, for each — the story by seconds, what assets it uses,
  how the program could play it (live layers, pre-rendered frames, size in MB), risks. Then build the 4 best.
- 6–10 seconds each, no sound needed, "Пропустити" is always there and works with Enter, Space and Esc.
- With `prefers-reduced-motion` a still final picture is shown at once.
- Light and dark backdrop; colours follow the chosen eye (at least two eyes to try).
- Motion as smooth as possible, no jerks at the seams; 60 frames per second in a normal browser.
- No other companies' logos or names, no stock clichés (particles for their own sake, lens flares, "welcome" typed letter
  by letter). No power supply in the PC: the owner does not want one.
- Realistic for the program: up to about 4 MB of extra assets, CPU drawing only.

## Result

- `index.html` + `intro.js` (+ images as `.webp`, in total up to 6 MB): one page, a switch between the variants, replay,
  half speed, light/dark, the eye. It opens from `file://` with no build step and no network.
- `concepts.md`, `shots/` — four frames of every variant (start, two middles, end) as `.webp`.
- Check it yourself: no console errors, all variants reach the end, skip works.
- Do not commit, do not touch git. Do not read or print anything from user profile folders.

Report: files made, what you checked and how, what is unfinished.
