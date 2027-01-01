# From echoes to people

An echo travelling 10 m could have bounced off many different points. On a floor plan those points form an ellipse with the router and receiver at its two foci. The phase difference between antennas narrows the choices, but two mirror positions can still look alike.

We try positions 5 cm apart. At each point we predict the travel distance and antenna phase difference. We compare them with the measured values, treating angles near +180° and −180° as neighbours. When distant points fit almost equally well, the other receivers help pick one. Each receiver gets one vote per group of points less than 35 cm apart.

## Keeping an ID

Suppose track 7 is at x = 2 m, walking right at 1 m/s. In 50 ms it should reach 2.05 m. A Kalman filter moves the prediction towards the next measurement and updates the speed. Matching considers all walkers together so two IDs cannot claim the same point.

- With several receivers, a new track needs two votes on three consecutive updates. With one configured receiver it needs three single votes.
- First match within 55 cm. A lone vote can then correct a confirmed, unmatched track within 30 cm.
- Without a match, publish a prediction. At 450 ms without support the ID expires. A walker who stops for longer may return under a new ID.

The result is a floor position. The three measurements in mD-Track 3D do not tell us height. See [output](../output/README.md) for what the viewer receives.
