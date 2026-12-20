---
status: accepted (built)
---

# The host's bypass lets the echoes ring out

From Open Bass Pedalboard's spillover trails (its ADR 0062), applied to the plugin's bypass. The plugin declares its own `bypass` parameter as the host's bypass, so hosts keep running it while bypassed.

- Bypassing fades the loop's input and the output over 10 ms to the dry input.
- With **Trails** on (`trails`, the default) the echoes keep their level and ring out, with ducking and width as set.
- The trail parks once the echoes have been below -80 dB for one lap of the longest delay plus 100 ms, so a long delay's gap between repeats doesn't end it. After 6 s, or four laps if longer, it fades out over 50 ms.
- Once parked (or at once with Trails off), the output is the input bit for bit and the loop isn't run.
- Coming back after it has parked clears the loop first, so an old echo is never replayed. Coming back during a trail carries on with it.
- A session that opens bypassed starts parked.

The bypass and Trails are left alone by factory and user presets.

## Consequences

- A bypassed plugin still costs CPU while it rings.
- A host that stops processing a bypassed plugin itself, instead of using the parameter, gets no trail.
- The dry signal is never delayed: the plugin still has no latency.
