# Reading the simulator

The router transmits one stream. Each receiver supplies its **own** stream of packets through `cc_core::CsiSource`. In a packet, `rx = 0` and `rx = 1` refer to the two antennas on that receiver. They do not select two receivers.

1. Match each source by the ID in the [hardware file](../hardware/README.md).
2. Wait for the same time on every stream. A packet that arrives early stays buffered. A later timestamp reveals a missing packet. Reject repeated, backwards or off-clock timestamps.
3. Read the complex numbers in antenna order, then frequency order. A missing value makes this receiver unavailable for windows containing that packet. A measured zero remains zero.
4. At 200 packets per second collect 25 packets, covering 0 to 120 ms. Estimate the position at the middle packet, 60 ms. Move forward 10 packets and repeat at 110 ms, 160 ms and so on.

Between windows the tracker does nothing. An unavailable receiver gives no evidence. A complete window with no moving [echoes](../mdtrack/README.md) still cannot prove the room is empty.
