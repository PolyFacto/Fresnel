# Input

## Goals

- Keyboard and mouse.
- Gamepads: **Xbox** and **PlayStation 5** at minimum, through Steam.
- Players can rebind controls.

## Design (proposal)

- **Actions, not keys**: the game reads actions (`attack`, `dodge`, `move`), never raw buttons. Bindings are data.
- **Backends**:
  - keyboard and mouse: `winit`;
  - gamepads under Steam: **Steam Input** (Xbox, PS4/PS5, Switch Pro, Steam Deck, rebinding UI, correct button glyphs);
  - gamepads outside Steam: `gilrs`, **in development builds only**. Release builds rely on Steam Input.
    If a game is ever sold outside Steam, this choice must be revisited.
- **Button glyphs**: the UI shows the right icon (A/✕) for the active device.

See [open-questions.md](../open-questions.md) for the pending choices.
