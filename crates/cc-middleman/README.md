# Track walkers from simulated Wi-Fi

Run from the repository root.

```sh
cargo run -p cc-viewer -- --pipeline config/middleman.example.toml
```

Two walkers appear on a 5 m × 4 m floor. One starts a second later. Coloured markers are estimates. Hollow rings show scripted positions for comparison. Use **View → Scenario** to replay or choose another walk. Leave **Estimate positions** on to use the same radios. Try **Walk, stop, walk** to see why a motion tracker loses someone who stands still.

For the same walk without a window, run the following command.

```sh
cargo run -p cc-pipeline -- config/middleman.example.toml
```

## Follow a packet

1. [Input](src/input/README.md) aligns one stream per receiver on a shared clock.
2. [Hardware](src/hardware/README.md) matches each receiver and antenna to its physical location.
3. [mD-Track](src/mdtrack/README.md) separates moving reflections in a short burst of packets.
4. [Localisation](src/localisation/README.md) finds floor positions and keeps temporary IDs.
5. [Output](src/output/README.md) sends measurements and short predictions to the viewer.

The estimator sees radio measurements and geometry only. The runner compares the finished estimates with the scripted positions at the middle of each window. It pairs each person once within 2 m and reports how many expected positions are within 35 cm. Error percentiles describe matched positions only.

At 200 Hz, seed 42, the supplied four-second example gives 78 updates and 134 of 156 positions within 35 cm. Both walkers match on 58 of 59 updates while both move. These results are simulator-verified. The headless timing includes the 60 ms window delay and unpaced computation.

Height is unknown. This mode raises zone entries on measurements only. For the scripted fall demonstration select **Fall** with **Estimate positions** off.
