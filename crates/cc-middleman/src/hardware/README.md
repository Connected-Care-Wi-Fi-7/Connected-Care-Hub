# Connecting the radios

Start with [hardware.toml](../../hardware.toml). A receiver is a Wi-Fi device with two antennas. Its **ID** selects one packet stream. Its **chains** are the two channel indices in each packet, in physical antenna order. Use `[0, 1]` when channel 0 corresponds to antenna 0. Swap them only if the cables are reversed. This changes the sign of the measured phase difference.

The comments collect the example's measurements in one place. Active values have one owner.

| To change | Edit |
| --- | --- |
| Receiver IDs to read and channel order | [hardware.toml](../../hardware.toml) |
| Router, antenna locations, channel and tones | [simulator layout](../../../cc-sim/layouts/two-receivers.toml) |
| Room origin, dimensions and display cells | [space](../../../../config/space.example.toml) |
| Scene, sample rate, seed and file paths | [run configuration](../../../../config/middleman.example.toml) |

Measure in metres from the floor corner. The simulator gives antenna 0 and a direction from 0 to 1, anticlockwise from +x. At 90° the second antenna is directly along +y. Python uses the midpoint and a facing angle 90° greater. We use both antenna coordinates directly.

Keep each pair within half the shortest wavelength to avoid ambiguous phase wraps. The first experiment assumes equal mounting heights, shared phase within each pair and aligned packet times. The [input adapter](../input/README.md) never compares absolute phase across devices.
