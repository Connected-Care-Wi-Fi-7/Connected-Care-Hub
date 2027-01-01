use glam::DVec2;

/// Minimum total walking distance with a fixed penalty for each missed prediction.
/// Each observation can support at most one track. Extra columns allow misses.
pub(crate) fn assign(predicted: &[DVec2], observed: &[DVec2], gate_m: f64) -> Vec<(usize, usize)> {
    // Rectangular Hungarian assignment. Column 0 starts each augmenting path.
    let columns = observed.len() + predicted.len();
    let mut owner = vec![0; columns + 1];
    let mut previous = vec![0; columns + 1];
    let mut row_price = vec![0.0; predicted.len() + 1];
    let mut column_price = vec![0.0; columns + 1];

    for row in 1..=predicted.len() {
        owner[0] = row;
        let mut column = 0;
        let mut visited = vec![false; columns + 1];
        let mut slack = vec![f64::INFINITY; columns + 1];
        while owner[column] != 0 {
            visited[column] = true;
            let i = owner[column];
            let mut next = 0;
            for j in 1..=columns {
                if visited[j] {
                    continue;
                }
                let cost = match observed.get(j - 1) {
                    Some(point) => {
                        let distance = predicted[i - 1].distance(*point);
                        if distance < gate_m {
                            distance
                        } else {
                            f64::INFINITY
                        }
                    }
                    None => gate_m,
                };
                let extra = cost - row_price[i] - column_price[j];
                if extra < slack[j] {
                    slack[j] = extra;
                    previous[j] = column;
                }
                if slack[j] < slack[next] {
                    next = j;
                }
            }
            // Lower the cheapest unvisited edge to zero without disturbing matches.
            let delta = slack[next];
            for j in 0..=columns {
                if visited[j] {
                    row_price[owner[j]] += delta;
                    column_price[j] -= delta;
                } else {
                    slack[j] -= delta;
                }
            }
            column = next;
        }
        // Follow the path backwards, moving earlier matches to make room.
        while column != 0 {
            let parent = previous[column];
            owner[column] = owner[parent];
            column = parent;
        }
    }
    (1..=observed.len())
        .filter(|&j| owner[j] != 0)
        .map(|j| (owner[j] - 1, j - 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_globally_optimal_assignment_over_greedy() {
        // Track 0 is at x=0, Track 1 is at x=0.4.
        // Obs 0 is at x=0.3 (closest to Track 1 at 0.1), Obs 1 is at x=0.8 (0.4 from Track 1, 0.8 from Track 0 > gate).
        // With gate 0.6:
        //   Greedy picks (1 -> 0) leaving Track 0 unmatched (total cost 0.1 + 0.6 = 0.7).
        //   Optimal picks (0 -> 0) and (1 -> 1) (total cost 0.3 + 0.4 = 0.7? Make Obs 0 at 0.25 -> 0.25 + 0.4 = 0.65 < 0.15 + 0.6 = 0.75).
        let predicted = [DVec2::new(0.0, 0.0), DVec2::new(0.4, 0.0)];
        let observed = [DVec2::new(0.25, 0.0), DVec2::new(0.8, 0.0)];
        let mut pairs = assign(&predicted, &observed, 0.6);
        pairs.sort_unstable();
        assert_eq!(pairs, [(0, 0), (1, 1)]);
    }

    #[test]
    fn respects_distance_gate_and_allows_unmatched_tracks() {
        let predicted = [DVec2::new(0.0, 0.0), DVec2::new(5.0, 5.0)];
        let observed = [DVec2::new(0.1, 0.0), DVec2::new(10.0, 10.0)];
        assert_eq!(assign(&predicted, &observed, 0.5), [(0, 0)]);
        assert!(assign(&predicted, &[], 0.5).is_empty());
        assert!(assign(&[], &observed, 0.5).is_empty());
    }
}
