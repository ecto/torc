# Do not order or build: A25, A25/bank, A26, A27

The board files live on the `hardware/torc-a25` and `hardware/torc-a27` branches. **Do not order or build any of these revisions.**

| Board | Fault |
|---|---|
| A25, A25/bank | J4 and J5 (XT30PW(2+2)-M power connectors) are assigned to the rear, but their holes fit the part only on the top |
| A26 | J4 and J5 are assigned to the top, but their holes are mirrored: the part does not fit |
| A27 | Same mirrored J4 and J5, plus [other open blockers](https://github.com/ecto/torc/blob/hardware/torc-a27/hardware/A27/fab/jlc/README.md) |

KiCad DRC passes on all of them. It cannot detect a mirrored land.

**If you already have one of these boards:** do not power it. Forcing the connector in from the other side may appear to fit, but changes which way the cable leaves the board. Check + and - at the connector with a meter first.

**Evidence:** the manufacturer's front view, its hole drawing and a 3D model of the part all give the same hand, and these boards have the opposite one for their assigned side. A real connector on a 1:1 print is still to be checked.
