---
status: accepted (built)
---

# Keyboard, labels and contrast

Following Open Bass Pedalboard (its ADR 0068).

- **Keyboard.** Every knob takes focus with Tab, shows a ring, and steps with the arrow keys (1%), Page Up and Down (10%), a tenth of that with Shift. A choice moves one step per press. The buttons already work with Space and Enter.
- **Labels.** Each knob gives egui a `WidgetInfo` with its name and value. Nothing reaches the OS yet: a plugin window is opaque to screen readers until an AccessKit bridge exists for egui-baseview.
- **Contrast.** The quiet grey for grid labels and tags is 136 (was 80, about 2:1), the darkest grey with 4.5:1 on every panel. Inactive knobs stay at 80: inactive controls are exempt, and the difference shows they're off.
- **Colour vision.** The left and right echoes (cyan and orange) and the two knob arc colours stay well apart under the protanopia, deuteranopia and tritanopia simulations, and left and right are also above and below the line. Tests in `editor.rs` check the real palette.

## Consequences

- A host that uses the arrow keys or Tab itself may take them before the plugin sees them.
- Not built: the AccessKit bridge and a text-size setting. Screen readers and host zoom are untested.
