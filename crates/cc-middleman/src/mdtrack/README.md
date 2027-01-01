# Separating echoes

A Wi-Fi signal can travel straight to a receiver or bounce off people and walls. Each antenna records their sum. The receiver measures many frequencies, called **tones**, in every packet. Each reading is a complex number. Its magnitude gives signal strength and its angle gives phase, the wave's position in a cycle.

First subtract the average over the window at each antenna and tone. A wall's reflection barely changes and cancels out. A walker changes the distance travelled, so their echo survives. A person standing still can disappear too.

## Why three dimensions?

| Compare | What changes | What we learn |
| --- | --- | --- |
| Different tones | Phase slope across frequencies | Total path from router via person to receiver, in metres |
| Antennas 0 and 1 | Phase of 1 relative to 0 | Possible arrival directions |
| Successive packets | Phase rotation over time | Doppler in Hz, positive for a shortening path |

The code tries known wave shapes and measures how strongly each matches the data. It searches motion first, estimates delay and antenna phase, then aligns the antennas and tones to refine the result.

Imagine a loud echo hiding a quiet one. Rebuild the loud wave and subtract it. Search what remains, then put each echo back individually to improve its fit. Stop after six echoes or when the next match is too weak. One person can give several echoes.

The [floor search](../localisation/README.md) uses the measurements to find people. For the original method see [Xie et al., section 3](https://wands.hk/papers/MobiCom_19_1.pdf).
